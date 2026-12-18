use super::*;
use crate::trading::RESTOCK_DAYS;
use crate::{
    content::{test_items, test_placements, test_powers, test_recipes},
    equipment::EquipmentSlot,
    quest::{
        CONTAIN_THE_HUSHCAPS, FIND_YOUR_FOOTING, FIND_YOUR_FOOTING_HOSTILE_REASON, LAST_LIGHT,
        QuestAction, QuestOutcome, QuestStatus, REST_BEFORE_THE_RELAY, restore_test_journal,
        test_journal, test_relay_journal,
    },
    storage::ChestId,
    ui::settings::SettingsMenu,
    ui::title::TitlePlugin,
    world::WorldLayout,
};
use bevy::{asset::AssetPlugin, ecs::system::RunSystemOnce, state::app::StatesPlugin};

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let dir =
            Self(std::env::temp_dir().join(format!("plutonian-save-test-{}", unique_suffix())));
        fs::create_dir_all(&dir.0).expect("create the test save directory");
        dir
    }

    fn path(&self) -> PathBuf {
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

fn bed_world(path: PathBuf) -> (World, Entity, Entity, Entity) {
    bed_world_with_placements(path, crate::content::test_placements())
}

fn bed_world_with_placements(
    path: PathBuf,
    placements: &Placements,
) -> (World, Entity, Entity, Entity) {
    let mut world = World::new();
    world.insert_resource(SaveSlot::open(path.parent().map(Path::to_path_buf)));
    world.insert_resource(test_journal());
    world.init_resource::<RunSave>();
    world.init_resource::<LiveAreaRecords>();
    world.init_resource::<OutpostSecurity>();
    world.init_resource::<ShopUnlocks>();
    world.init_resource::<SaveNotice>();
    world.init_resource::<NextState<GameState>>();
    world.init_resource::<Messages<SaveAtBed>>();
    world.init_resource::<Messages<SleepWithoutSaving>>();
    world.init_resource::<Messages<RenewArea>>();
    world.init_resource::<RespawnClock>();

    world.insert_resource(placements.stock(test_items()).expect("starter stock"));
    world.init_resource::<WeaponRackStorage>();
    world.init_resource::<CollectedPickups>();
    world.insert_resource(placements.clone());
    world.init_resource::<DungeonProgress>();

    let bed = world.spawn(CheckpointBed(STARTING_TENT_BED)).id();
    let player = world
        .spawn((
            Player::default(),
            crate::player::PlayerName("Test Player".into()),
        ))
        .id();
    world
        .get_mut::<Health>(player)
        .expect("player health")
        .set_current(21.0);
    world.spawn((
        Nemi,
        Health::new(30.0),
        Transform::default(),
        Collider::sphere(0.5),
    ));
    let mut corpse = Entity::PLACEHOLDER;
    use EncounterId::*;
    let enemies = crate::content::test_enemies();
    let authored = placements.encounters().map(|entry| {
        let definition = enemies.get(entry.enemy).expect("fixture enemy exists");
        (
            Added(entry.id),
            entry.area,
            entry.class(),
            Transform::from_translation(entry.position.into()),
            definition.body().health,
            definition
                .body()
                .loot
                .first()
                .map_or(ItemKind::Scrap, |entry| entry.item),
        )
    });
    let guards = placements.guard_posts().map(|entry| {
        (
            Guard(entry.post()),
            Area::Surface,
            entry.class(),
            entry.home(),
            140,
            ItemKind::Scrap,
        )
    });
    for (id, area, class, home, health, item) in authored.chain(guards) {
        let mut entity = world.spawn((
            id,
            class,
            home,
            Health::new(f64::from(health)),
            CorpseLoot::new(item, area),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ));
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

#[test]
fn sleeping_advances_clock_and_renews_only_due_areas() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world.resource_mut::<RespawnClock>().surface_last_kill = Some(0);
    for expected in 1..=5 {
        interact_with(&mut world, bed);
        let clock = world.resource::<RespawnClock>();
        assert_eq!(clock.day, expected);
        assert_eq!(clock.surface_last_kill, Some(0));
    }
    interact_with(&mut world, bed);
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, 6);
    assert_eq!(clock.surface_last_kill, None);
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved");
    assert_eq!(snapshot.world.day, 6);
    assert_eq!(snapshot.world.surface_last_kill, None);
}

#[test]
fn sleep_without_saving_advances_clock_heals_and_renews_without_checkpoint() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, player, _) = bed_world_with_placements(dir.path(), placements);
    interact_with(&mut world, bed);
    let saved_day = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("save before sleep-only choice")
        .world
        .day;
    let files_before = fs::read_dir(&dir.0).expect("save directory").count();
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.surface_last_kill = Some(0);
        clock.relay_last_kill = Some(4);
    }
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let guard = guard_entity(&mut world, GuardPost::West);
    let resident = world.spawn((NpcId::Isera, Health::new(64.0))).id();
    let disposable = encounter_entity(&mut world, ContentId::new("relay_junction_worm"));
    let consequential = encounter_entity(&mut world, ContentId::new("near_trail_worm"));
    let actors = [player, nemi, guard, resident, disposable, consequential];
    for actor in actors {
        world
            .get_mut::<Health>(actor)
            .expect("living actor health")
            .set_current(1.0);
    }
    let discovered = ContentId::new("hushcap_caverns");
    world
        .actor_data_mut::<DiscoveredLocations>()
        .0
        .insert(discovered);
    world.actor_data_mut::<LastDiscovery>().0 = Some(discovered);
    let mut renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();
    world.write_message(SleepWithoutSaving(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving system");

    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, 6);
    assert_eq!(clock.surface_last_kill, None);
    assert_eq!(clock.relay_last_kill, Some(4));
    let emitted: Vec<_> = renewals
        .read(world.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(emitted, [Area::Surface]);
    for actor in actors {
        let health = world.get::<Health>(actor).expect("restored living actor");
        assert_eq!(health.current(), health.maximum());
    }
    assert_eq!(world.actor_data::<LastDiscovery>().0, None);
    assert!(
        world
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&discovered)
    );
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep-only must preserve checkpoint")
            .world
            .day,
        saved_day
    );
    assert_eq!(
        world.resource::<SaveNotice>().text,
        Some("A new day dawns.")
    );
    assert_eq!(
        fs::read_dir(&dir.0).expect("save directory").count(),
        files_before
    );
}

fn interact_with(world: &mut World, entity: Entity) {
    world.resource_mut::<Messages<SaveAtBed>>().clear();
    world.write_message(SaveAtBed(entity));
    world.run_system_once(save_at_bed).expect("bed save system");
}

fn find_encounter(world: &mut World, id: EncounterId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, found)| (*found == id).then_some(entity))
        .expect("test encounter exists")
}

/// Kill a consequential guard and a disposable worm, leaving loot on both.
fn stage_corpses(world: &mut World) -> (Entity, Entity) {
    let guard = find_encounter(world, EncounterId::Guard(GuardPost::West));
    world
        .get_mut::<Health>(guard)
        .expect("guard health")
        .set_current(0.0);
    world.entity_mut(guard).insert((
        Dead,
        CorpseLoot {
            stacks: vec![
                Pickup {
                    item: ItemKind::Scrap,
                    quantity: 2,
                },
                Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 1,
                },
            ],
            area: Area::Surface,
        },
    ));
    let worm = find_encounter(world, EncounterId::Added(ContentId::new("near_trail_worm")));
    world
        .get_mut::<Health>(worm)
        .expect("worm health")
        .set_current(0.0);
    world.entity_mut(worm).insert((
        Dead,
        EncounterClass::Disposable,
        CorpseLoot {
            stacks: vec![Pickup {
                item: ItemKind::WormMeat,
                quantity: 3,
            }],
            area: Area::Surface,
        },
    ));
    (guard, worm)
}

#[test]
fn sleep_without_saving_then_saving_keeps_disposable_corpse_dead() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let (guard, worm) = stage_corpses(&mut world);
    let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    world.write_message(SleepWithoutSaving(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving system");
    assert!(world.get::<Dead>(worm).is_some());
    assert!(world.get::<Health>(worm).expect("worm health").is_empty());
    assert!(
        world
            .get::<CorpseLoot>(worm)
            .expect("cleared worm corpse")
            .is_empty()
    );
    assert_eq!(world.get::<Visibility>(worm), Some(&Visibility::Hidden));
    assert!(world.get::<Dead>(guard).is_some());
    assert!(world.get::<Health>(guard).expect("guard health").is_empty());
    assert_eq!(
        world
            .get::<CorpseLoot>(guard)
            .expect("guard corpse loot")
            .stacks,
        vec![
            Pickup {
                item: ItemKind::Scrap,
                quantity: 2,
            },
            Pickup {
                item: ItemKind::RoachMeat,
                quantity: 1,
            },
        ]
    );
    // A later bed save must still record the cleared kill, so loading
    // that save does not resurrect the worm before area renewal.
    interact_with(&mut world, bed);
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert!(snapshot.encounters[&worm_id].actor.dead);
    assert!(!snapshot.corpse_loot.contains_key(&worm_id));
    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world(fresh_dir.path());
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    let fresh_worm = find_encounter(&mut fresh, worm_id);
    assert!(fresh.get::<Dead>(fresh_worm).is_some());
    assert!(
        fresh
            .get::<CorpseLoot>(fresh_worm)
            .expect("worm corpse loot")
            .is_empty()
    );
    assert_eq!(
        fresh.get::<Visibility>(fresh_worm),
        Some(&Visibility::Hidden)
    );
}

/// Complete `last_light` in the world's journal and drain its XP, as the
/// experience system would before a bed interaction in the real schedule.
fn complete_last_light(world: &mut World) -> u64 {
    let beacon_xp = world
        .resource::<QuestJournal>()
        .completion_reward(LAST_LIGHT)
        .expect("last light reward");
    let mut journal = world.resource_mut::<QuestJournal>();
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        journal.record(action);
    }
    assert!(journal.beacon_powered());
    assert_eq!(
        journal.status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert!(journal.expects(QuestAction::EnteredRelay));
    assert_eq!(journal.take_completion_xp(), beacon_xp);
    beacon_xp
}

#[test]
fn sleep_and_save_after_the_beacon_completes_rest_before_the_relay_in_the_checkpoint() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let expected_xp = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    complete_last_light(&mut world);

    interact_with(&mut world, bed);

    let journal = world.resource::<QuestJournal>();
    assert!(journal.is_complete(REST_BEFORE_THE_RELAY));
    assert_eq!(
        world.resource_mut::<QuestJournal>().take_completion_xp(),
        expected_xp
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);

    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep and save checkpoint")
        .clone();
    let mut restored = restore_test_journal(&checkpoint.journal);
    assert!(restored.is_complete(REST_BEFORE_THE_RELAY));
    assert_eq!(restored.take_completion_xp(), 0);
    assert!(restored.expects(QuestAction::EnteredRelay));
    let mut expected_experience = Experience::default();
    let mut expected_progress = CharacterProgress::default();
    let _ = expected_experience.gain(expected_xp, &mut expected_progress);
    assert_eq!(checkpoint.player_experience(), expected_experience);
    assert_eq!(checkpoint.progression.level(), expected_progress.level);

    interact_with(&mut world, bed);
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
}

#[test]
fn sleep_without_saving_after_the_beacon_completes_rest_without_a_checkpoint_to_roll_back_to() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let expected_xp = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    complete_last_light(&mut world);
    assert!(world.resource::<RunSave>().checkpoint().is_none());

    world.write_message(SleepWithoutSaving(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving system");

    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(
        world.resource_mut::<QuestJournal>().take_completion_xp(),
        expected_xp
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        fs::read_dir(&dir.0)
            .expect("save directory")
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "save"))
            .count(),
        0
    );
    // Death with no bed checkpoint restarts the run: a fresh journal has
    // neither beacon nor rest progress, exactly as loading defaults does.
    let fresh = test_journal();
    assert_eq!(fresh.status(REST_BEFORE_THE_RELAY), None);
    assert!(!fresh.beacon_powered());

    world.write_message(SleepWithoutSaving(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("repeated sleep without saving system");
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
}

#[test]
fn failed_bed_save_after_the_beacon_leaves_rest_before_the_relay_active() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    for actor in [player, nemi] {
        world
            .get_mut::<Health>(actor)
            .expect("actor health")
            .set_current(1.0);
    }
    let expected_xp = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    complete_last_light(&mut world);
    world.insert_resource(SaveSlot::open(None));

    interact_with(&mut world, bed);

    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, 0);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    for actor in [player, nemi] {
        assert_eq!(
            world.get::<Health>(actor).expect("actor health").current(),
            1.0
        );
    }
    assert_eq!(
        world
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);

    // The failed attempt left live state untouched, so retrying the bed
    // save with a working slot completes the quest in the checkpoint.
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));
    interact_with(&mut world, bed);
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(
        world.resource_mut::<QuestJournal>().take_completion_xp(),
        expected_xp
    );
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("retry bed save checkpoint");
    assert!(restore_test_journal(&checkpoint.journal).is_complete(REST_BEFORE_THE_RELAY));
}

#[test]
fn corpse_loot_validation_rejects_bad_stacks_and_stray_keys() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    stage_corpses(&mut world);
    interact_with(&mut world, bed);
    let base = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert!(base.is_valid());
    let guard = EncounterId::Guard(GuardPost::West);
    let mut unknown_id = base.clone();
    unknown_id.corpse_loot.insert(
        EncounterId::Added(ContentId::new("no_such_fight")),
        vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        }],
    );
    assert!(!unknown_id.is_valid());
    let mut live_key = base.clone();
    live_key.corpse_loot.insert(
        EncounterId::Added(ContentId::new("far_trail_worm")),
        vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        }],
    );
    assert!(!live_key.is_valid());
    let mut zero_quantity = base.clone();
    zero_quantity.corpse_loot.insert(
        guard,
        vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 0,
        }],
    );
    assert!(!zero_quantity.is_valid());
    let mut quest_item = base.clone();
    quest_item.corpse_loot.insert(
        guard,
        vec![Pickup {
            item: ItemKind::BeaconCore,
            quantity: 1,
        }],
    );
    assert!(!quest_item.is_valid());
    let mut empty_stacks = base.clone();
    empty_stacks.corpse_loot.insert(guard, Vec::new());
    assert!(!empty_stacks.is_valid());
    // Structural decoding cannot see the placement catalog, so an authored
    // dead encounter's loot is well-formed even when the catalog later
    // classifies it as disposable. Catalog-aware loading prunes it.
    let mut authored_key = base.clone();
    authored_key.corpse_loot.insert(
        EncounterId::Added(ContentId::new("near_trail_worm")),
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 1,
        }],
    );
    assert!(authored_key.is_valid());
}

#[test]
fn npc_corpse_loot_validation_keeps_the_cellar_key_single() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let base = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert!(base.is_valid());
    let key = Pickup {
        item: ItemKind::CellarKey,
        quantity: 1,
    };
    let dead_keeper = |loot: Vec<Pickup>| {
        let mut keeper = base
            .npcs
            .get(&NpcId::Nemi)
            .expect("checkpoint carries Nemi")
            .clone();
        keeper.actor.dead = true;
        keeper.corpse_loot = loot;
        keeper
    };

    // A dead keeper holding the unlooted key is the one valid carrier.
    let mut unlooted = base.clone();
    unlooted
        .npcs
        .insert(NpcId::Innkeeper, dead_keeper(vec![key]));
    assert!(unlooted.is_valid());

    // A living keeper carrying corpse loot is not a state the game writes.
    let mut living = base.clone();
    let mut keeper = dead_keeper(vec![key]);
    keeper.actor.dead = false;
    living.npcs.insert(NpcId::Innkeeper, keeper);
    assert!(!living.is_valid());

    // No other NPC's corpse may hold the key.
    let mut nemi_loot = base.clone();
    nemi_loot.npcs.insert(NpcId::Nemi, dead_keeper(vec![key]));
    assert!(!nemi_loot.is_valid());

    // Two copies anywhere in the snapshot cannot both be real.
    let mut duplicated = base.clone();
    duplicated
        .npcs
        .insert(NpcId::Innkeeper, dead_keeper(vec![key]));
    assert!(
        duplicated
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    assert!(!duplicated.is_valid());

    // The handed-over state: the player carries the key, the journal
    // records issuance, and the dead keeper's remaining corpse holds
    // only other contents.
    let mut handed_over = base.clone();
    assert!(
        handed_over
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    handed_over.npcs.insert(
        NpcId::Innkeeper,
        dead_keeper(vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        }]),
    );
    let mut journal = crate::quest::restore_test_journal(&handed_over.journal);
    journal.record(QuestAction::ReceivedCellarKey);
    handed_over.journal = journal.snapshot();
    assert!(handed_over.is_valid(), "handover state must save");

    // A carried key without the issuance fact would rebuild a second
    // copy beside the living keeper's catalog key.
    let mut carried_unissued = base.clone();
    assert!(
        carried_unissued
            .inventory
            .add(ItemKind::CellarKey, 1, test_items())
    );
    assert!(!carried_unissued.is_valid());

    // An issued key left on the corpse would duplicate on looting.
    let mut issued_on_corpse = base.clone();
    issued_on_corpse
        .npcs
        .insert(NpcId::Innkeeper, dead_keeper(vec![key]));
    let mut journal = crate::quest::restore_test_journal(&issued_on_corpse.journal);
    journal.record(QuestAction::ReceivedCellarKey);
    issued_on_corpse.journal = journal.snapshot();
    assert!(!issued_on_corpse.is_valid());

    // Encounter corpses never carry the key either.
    let mut encounter_loot = base.clone();
    encounter_loot
        .corpse_loot
        .insert(EncounterId::Guard(GuardPost::West), vec![key]);
    assert!(!encounter_loot.is_valid());
}

#[test]
fn apply_catalogs_prunes_corpse_loot_without_a_dead_encounter() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    stage_corpses(&mut world);
    interact_with(&mut world, bed);
    let mut snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    let guard = EncounterId::Guard(GuardPost::West);
    assert!(snapshot.corpse_loot.contains_key(&guard));
    snapshot.corpse_loot.insert(
        EncounterId::Added(ContentId::new("no_such_fight")),
        vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        }],
    );
    snapshot.corpse_loot.insert(
        EncounterId::Added(ContentId::new("far_trail_worm")),
        vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        }],
    );
    snapshot.corpse_loot.insert(
        EncounterId::Added(ContentId::new("near_trail_worm")),
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 1,
        }],
    );
    snapshot
        .apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("pruning keeps the snapshot loadable");
    assert!(
        !snapshot
            .corpse_loot
            .contains_key(&EncounterId::Added(ContentId::new("no_such_fight")))
    );
    assert!(
        !snapshot
            .corpse_loot
            .contains_key(&EncounterId::Added(ContentId::new("far_trail_worm")))
    );
    assert!(
        !snapshot
            .corpse_loot
            .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
    );
    assert!(snapshot.corpse_loot.contains_key(&guard));
}

#[test]
fn catalog_validation_rejects_disposable_corpse_loot_and_credit_but_load_prunes_them() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    stage_corpses(&mut world);
    interact_with(&mut world, bed);
    let mut snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    let disposable = EncounterId::Added(ContentId::new("near_trail_worm"));
    let live_disposable = EncounterId::Added(ContentId::new("far_trail_worm"));
    snapshot.corpse_loot.insert(
        disposable,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 1,
        }],
    );
    snapshot
        .experience
        .encounter_contributions
        .insert(live_disposable);
    assert!(
        snapshot.is_valid(),
        "structural decoding accepts both records"
    );

    let error = validate_fixture_placements(&snapshot, crate::content::test_placements())
        .expect_err("the authoring tool rejects disposable persistence");
    assert!(error.to_string().contains("non-consequential"));

    snapshot
        .apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("loading prunes records for disposable placements");
    assert!(!snapshot.corpse_loot.contains_key(&disposable));
    assert!(
        !snapshot
            .experience
            .encounter_contributions
            .contains(&live_disposable)
    );
    assert!(
        snapshot
            .corpse_loot
            .contains_key(&EncounterId::Guard(GuardPost::West))
    );
}

#[test]
fn bed_save_round_trips_consequential_corpse_loot_but_not_disposable_loot() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let (guard, worm) = stage_corpses(&mut world);
    interact_with(&mut world, bed);
    // Sleep-and-save commits the shared sleep effects, so the disposable
    // corpse is cleared and hidden while the guard corpse persists.
    assert!(world.get::<Dead>(worm).is_some());
    assert!(
        world
            .get::<CorpseLoot>(worm)
            .expect("cleared worm corpse")
            .is_empty()
    );
    assert_eq!(world.get::<Visibility>(worm), Some(&Visibility::Hidden));
    assert!(world.get::<Dead>(guard).is_some());
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .clone();
    assert_eq!(
        snapshot.corpse_loot[&EncounterId::Guard(GuardPost::West)],
        vec![
            Pickup {
                item: ItemKind::Scrap,
                quantity: 2,
            },
            Pickup {
                item: ItemKind::RoachMeat,
                quantity: 1,
            },
        ]
    );
    assert!(
        !snapshot
            .corpse_loot
            .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
    );
    // Restore into a fresh world: the guard keeps its stacks and stays
    // lootable, while the worm stays a hidden, empty husk.
    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world(fresh_dir.path());
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    let fresh_guard = find_encounter(&mut fresh, EncounterId::Guard(GuardPost::West));
    assert!(fresh.get::<Dead>(fresh_guard).is_some());
    assert!(fresh.get::<Collider>(fresh_guard).is_none());
    assert_eq!(
        fresh
            .get::<CorpseLoot>(fresh_guard)
            .expect("guard corpse loot")
            .stacks,
        vec![
            Pickup {
                item: ItemKind::Scrap,
                quantity: 2,
            },
            Pickup {
                item: ItemKind::RoachMeat,
                quantity: 1,
            },
        ]
    );
    assert!(fresh.get::<Visibility>(fresh_guard).is_none());
    let fresh_worm = find_encounter(
        &mut fresh,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    assert!(fresh.get::<Dead>(fresh_worm).is_some());
    assert!(
        fresh
            .get::<CorpseLoot>(fresh_worm)
            .expect("worm corpse loot")
            .is_empty()
    );
    assert_eq!(
        fresh.get::<Visibility>(fresh_worm),
        Some(&Visibility::Hidden)
    );
    // Once the guard is fully looted, the next save records no loot and
    // the corpse does not return on load.
    world
        .get_mut::<CorpseLoot>(guard)
        .expect("looted guard corpse")
        .stacks
        .clear();
    let day = world.resource::<RespawnClock>().day;
    *world.resource_mut::<RespawnClock>() = RespawnClock {
        day: day + RESPAWN_DAYS - 1,
        surface_last_kill: Some(day),
        ..default()
    };
    interact_with(&mut world, bed);
    assert!(
        world
            .resource::<Messages<RenewArea>>()
            .get_cursor()
            .read(world.resource::<Messages<RenewArea>>())
            .any(|renewal| renewal.0 == Area::Surface)
    );
    let resave = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("resave after looting")
        .clone();
    assert!(
        !resave
            .corpse_loot
            .contains_key(&EncounterId::Guard(GuardPost::West))
    );
    let reloaded_dir = TestDirectory::new();
    let (mut reloaded, _, _, _) = bed_world(reloaded_dir.path());
    reloaded.insert_resource(RunSave(Some(Arc::new(resave))));
    reloaded
        .run_system_once(restore_actors)
        .expect("restore resave");
    let reloaded_guard = find_encounter(&mut reloaded, EncounterId::Guard(GuardPost::West));
    assert!(reloaded.get::<Dead>(reloaded_guard).is_some());
    assert!(
        reloaded
            .get::<CorpseLoot>(reloaded_guard)
            .expect("guard corpse loot")
            .is_empty()
    );
    assert_eq!(
        reloaded.get::<Visibility>(reloaded_guard),
        Some(&Visibility::Hidden)
    );
}

#[test]
fn inspection_reports_complete_current_snapshot_without_changing_the_save() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let before = fs::read(&file).expect("read game-written save");
    let data = crate::save_inspector::inspect(Some(&file)).expect("inspect game save");
    assert_eq!(data["format_version"], u64::from(SAVE_FORMAT_VERSION));
    assert_eq!(data["player_name"], "Test Player");
    assert_eq!(data["checkpoint_bed"], STARTING_TENT_BED.as_str());
    assert!(data["journal"]["progress"].get("last_light").is_some());
    assert_eq!(
        data["journal"]["tracked"],
        serde_json::json!(["last_light"]),
        "inspection reports the saved tracked choices"
    );
    assert_eq!(data["encounters"]["relay_roach"]["actor"]["dead"], true);
    for field in [
        "inventory",
        "equipment",
        "progression",
        "meal",
        "experience",
        "scrip",
        "chests",
        "weapon_rack",
        "dungeons",
        "pickups",
        "collected_pickups",
        "cavern_defeats",
        "world",
        "npcs",
        "merchants",
    ] {
        assert!(data.get(field).is_some(), "missing {field}");
    }
    let report = crate::save_inspector::text_report(&data);
    for expected in ["Test Player", "last_light", "relay_roach", "dead: true"] {
        assert!(report.contains(expected), "report missing {expected}");
    }
    assert_eq!(fs::read(&file).expect("read save after inspection"), before);
    let mut loaded = read_save(&file).expect("game reads inspected save");
    loaded
        .apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("game validates inspected save against catalogs");
}

#[test]
fn tracked_quests_survive_the_save_codec() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut checkpoint = read_save(&file).expect("bed checkpoint");
    assert_eq!(checkpoint.journal.tracked, [LAST_LIGHT.to_owned()]);

    let write_checkpoint = |snapshot: &Snapshot| {
        let npcs = content_ids::wire_npcs(&snapshot.npcs);
        let mut bytes = HEADER.to_vec();
        bytes.extend(bitcode::encode(&(content_ids::encode(snapshot), npcs)));
        fs::write(&file, bytes).expect("rewrite checkpoint");
    };

    checkpoint.journal.tracked.clear();
    write_checkpoint(&checkpoint);
    let loaded = read_save(&file).expect("empty tracked list checkpoint");
    assert!(
        loaded.journal.tracked.is_empty(),
        "an empty tracked list round-trips through the codec"
    );
    assert!(
        restore_test_journal(&loaded.journal)
            .tracked_quests()
            .is_empty(),
        "restoring an empty tracked list tracks nothing"
    );

    let mut journal = test_journal();
    for action in [
        QuestAction::DiscoveredWormNest,
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        journal.record(action);
    }
    let full = ["worm_nest", crate::quest::OLD_RELAY, REST_BEFORE_THE_RELAY];
    assert_eq!(
        journal
            .tracked_quests()
            .iter()
            .map(|id| id.as_str())
            .collect::<Vec<_>>(),
        full,
        "the fixture journal tracks a full list of active quests"
    );
    checkpoint.journal = journal.snapshot();
    write_checkpoint(&checkpoint);
    let loaded = read_save(&file).expect("full tracked list checkpoint");
    assert_eq!(
        loaded.journal.tracked,
        full.map(|id| id.to_owned()),
        "a full tracked list round-trips through the codec in order"
    );
    assert_eq!(
        restore_test_journal(&loaded.journal)
            .tracked_quests()
            .iter()
            .map(|id| id.as_str())
            .collect::<Vec<_>>(),
        full,
        "restoring the decoded checkpoint brings back the full tracked list"
    );
}

/// Committed inspector fixture in inspect/create JSON form.
///
/// Tests build a current-version binary from this source, so editing
/// the JSON changes what the tests inspect.
const INSPECTOR_JSON: &str = include_str!("../../tests/fixtures/inspector.json");

/// Build a current-version save from the committed JSON fixture.
///
/// Validates the JSON into `dir` with the save tool's create-from-JSON
/// command, returning the generated save beside a removed staging input.
fn inspector_save(dir: &TestDirectory) -> PathBuf {
    let input = dir.0.join("inspector.fixture.json");
    let output = dir.0.join("inspector.save");
    fs::write(&input, INSPECTOR_JSON).expect("write inspector JSON fixture");
    crate::save_inspector::create(&input, &output).expect("create inspector save from JSON");
    fs::remove_file(&input).expect("remove staging inspector JSON");
    output
}

#[test]
fn inspector_fixture_with_unknown_pickup_area_is_rejected() {
    let dir = TestDirectory::new();
    let mut json: serde_json::Value =
        serde_json::from_str(INSPECTOR_JSON).expect("inspector fixture parses");
    json["pickups"][0]["area"] = serde_json::json!("Nowhere");
    let input = dir.0.join("bad-area.json");
    fs::write(&input, json.to_string()).expect("write bad-area fixture");
    let output = dir.0.join("bad-area.save");

    let error = crate::save_inspector::create(&input, &output)
        .expect_err("unknown pickup ownership is rejected");
    assert!(error.to_string().contains("Nowhere"), "{error}");
    assert!(
        !output.exists(),
        "no save is written for a rejected fixture"
    );
}

#[test]
fn tent_bed_save_round_trips_its_stable_identity() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let saved = read_save(&file).expect("tent checkpoint");
    assert_eq!(saved.checkpoint_bed, STARTING_TENT_BED);
    let data = crate::save_inspector::inspect(Some(&file)).expect("inspect tent save");
    assert_eq!(data["checkpoint_bed"], STARTING_TENT_BED.as_str());
    let origin = checkpoint_origin(STARTING_TENT_BED).expect("tent bed resolves");
    assert_eq!(origin.area, Area::Surface);
    assert_eq!(origin.arrival, WorldLayout::Campaign.initial_spawn());
    let inn = checkpoint_origin(CROSSING_INN_BED).expect("inn bed resolves");
    assert_eq!(inn.area, Area::Surface);
    assert!(inn.arrival.is_finite());
    assert!(checkpoint_origin(ContentId::new("no_such_bed")).is_none());
}

#[test]
fn new_session_records_seed_the_absent_surface_from_the_checkpoint() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut snapshot = read_save(&dir.path()).expect("tent checkpoint");
    snapshot.world.guards_hostile = true;
    snapshot
        .npcs
        .get_mut(&NpcId::Nemi)
        .expect("checkpointed Nemi")
        .actor
        .dead = true;
    let merchant_id = ContentId::new("tovan");
    snapshot.merchants.insert(
        merchant_id,
        crate::trading::SavedMerchant {
            stock: BTreeMap::from([(ItemKind::Scrap, 3)]),
            purse: 77,
            restock_started_day: Some(1),
        },
    );

    let records = LiveAreaRecords::for_new_session(
        Some(&snapshot),
        crate::content::test_placements(),
        &[],
        Area::WormNest,
    );
    assert!(records.is_absent(Area::Surface));
    assert!(!records.is_absent(Area::WormNest));
    assert!(records.guards_hostile());
    let surface = records.state(Area::Surface);
    assert!(surface.npcs[&NpcId::Nemi].actor.dead);
    let merchant = surface.merchants[&merchant_id].clone();
    assert_eq!(merchant.purse(), 77);
    assert_eq!(merchant.stock_of(ItemKind::Scrap), 3);
}

#[test]
fn inspector_fixture_with_missing_or_unknown_checkpoint_bed_is_rejected() {
    let dir = TestDirectory::new();
    let mut missing: serde_json::Value =
        serde_json::from_str(INSPECTOR_JSON).expect("inspector fixture parses");
    missing
        .as_object_mut()
        .expect("fixture object")
        .remove("checkpoint_bed");
    let mut unknown: serde_json::Value =
        serde_json::from_str(INSPECTOR_JSON).expect("inspector fixture parses");
    unknown["checkpoint_bed"] = serde_json::json!("no_such_bed");
    for (label, json, expected) in [
        ("missing", &missing, "checkpoint_bed"),
        ("unknown", &unknown, "no_such_bed"),
    ] {
        let input = dir.0.join(format!("{label}-bed.json"));
        let output = dir.0.join(format!("{label}-bed.save"));
        fs::write(&input, json.to_string()).expect("write bed fixture");
        let error = crate::save_inspector::create(&input, &output)
            .expect_err("fixture without a resolvable bed is rejected");
        assert!(error.to_string().contains(expected), "{error}");
        assert!(
            !output.exists(),
            "no save is written for a rejected fixture"
        );
    }
}

#[test]
fn save_with_unknown_checkpoint_bed_is_unreadable() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut snapshot = read_save(&file).expect("valid checkpoint");
    snapshot.checkpoint_bed = ContentId::new("no_such_bed");
    let npcs = content_ids::wire_npcs(&snapshot.npcs);
    let mut bytes = HEADER.to_vec();
    bytes.extend(bitcode::encode(&(content_ids::encode(&snapshot), npcs)));
    fs::write(&file, bytes).expect("write snapshot naming an unknown bed");

    let error = read_save(&file)
        .err()
        .expect("unknown checkpoint bed is rejected");
    assert!(error.to_string().contains("no_such_bed"), "{error}");
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert!(
        slot.entries[0].name.is_none(),
        "unknown checkpoint bed is listed as unreadable"
    );
    let mut run = RunSave::default();
    assert!(
        !slot.load_into(
            0,
            &mut run,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        ),
        "unknown checkpoint bed cannot be loaded through the slot"
    );
    assert!(
        run.checkpoint().is_none(),
        "no fallback checkpoint is loaded"
    );
}

#[test]
fn inspector_game_fixture_loads_with_current_catalogs_and_quest_journal() {
    let dir = TestDirectory::new();
    let file = inspector_save(&dir);
    let before = fs::read(&file).expect("read fixture");
    crate::save_inspector::inspect(Some(&file)).expect("inspect fixture");
    let mut save = read_save(&file).expect("decode inspected fixture");
    save.apply_catalogs(
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    )
    .expect("validate inspected fixture");
    assert_eq!(
        save.corpse_loot[&EncounterId::Guard(GuardPost::West)],
        vec![Pickup {
            item: ItemKind::parse("guard_polearm").expect("shipped guard weapon"),
            quantity: 1,
        }],
        "the fixture's dead guard round-trips its corpse stacks through the wire format"
    );
    let catalog =
        ron::from_str(include_str!("../../data/quests/catalog.quest.ron")).expect("quest catalog");
    QuestJournal::from_snapshot(catalog, WorldLayout::Campaign, &save.journal)
        .expect("restore inspected quest journal");
    assert_eq!(fs::read(&file).expect("read inspected fixture"), before);
}

#[test]
fn inspector_rejects_decodable_but_invalid_saved_contents() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut snapshot = read_save(&file).expect("valid checkpoint");
    snapshot.player_name.clear();
    let npcs = content_ids::wire_npcs(&snapshot.npcs);
    let mut bytes = HEADER.to_vec();
    bytes.extend(bitcode::encode(&(content_ids::encode(&snapshot), npcs)));
    fs::write(&file, bytes).expect("write invalid snapshot");
    let error = crate::save_inspector::inspect(Some(&file)).expect_err("invalid snapshot rejected");
    assert!(error.to_string().contains("Invalid save contents"));
}

#[test]
fn save_directory_selection_prefers_smoke_then_override_then_default() {
    let smoke = PathBuf::from("/tmp/smoke");
    let override_path = PathBuf::from("/tmp/golden");
    let default_path = PathBuf::from("/tmp/default");
    assert_eq!(
        select_save_directory(Some(smoke.clone()), Some(override_path.clone()), || Some(
            default_path.clone()
        )),
        Some(smoke)
    );
    assert_eq!(
        select_save_directory(None, Some(override_path.clone()), || Some(
            default_path.clone()
        )),
        Some(override_path)
    );
    assert_eq!(
        select_save_directory(None, None, || Some(default_path.clone())),
        Some(default_path)
    );
    assert_eq!(select_save_directory(None, None, || None), None);
}

#[test]
fn override_directory_confines_listing_loading_saving_and_deletion() {
    let default_dir = TestDirectory::new();
    let override_dir = TestDirectory::new();
    let (mut default_world, default_bed, _, _) = bed_world(default_dir.path());
    interact_with(&mut default_world, default_bed);
    let default_file = default_dir.path();
    let default_bytes = fs::read(&default_file).expect("default save");

    let (mut world, bed, _, _) = bed_world(override_dir.path());
    let selected = select_save_directory(None, Some(override_dir.0.clone()), || {
        Some(default_dir.0.clone())
    });
    world.insert_resource(SaveSlot::open(selected));
    interact_with(&mut world, bed);
    interact_with(&mut world, bed);
    let slot = SaveSlot::open(Some(override_dir.0.clone()));
    assert_eq!(slot.entries.len(), 2);
    assert!(
        slot.entries
            .iter()
            .all(|entry| entry.name.as_deref() == Some("Test Player") && entry.modified.is_some())
    );
    let first_entry = slot.entries[0].path.clone();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
        .init_asset::<Image>()
        .init_state::<GameState>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::controls::Keybinds>()
        .init_resource::<SettingsMenu>()
        .init_resource::<RunSave>()
        .insert_resource(test_items().clone())
        .insert_resource(crate::content::test_placements().clone())
        .insert_resource(crate::content::test_powers().clone())
        .insert_resource(crate::content::test_recipes().clone())
        .insert_resource(slot)
        .add_plugins(TitlePlugin);
    app.update();
    let press = |app: &mut App, key| {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
    };
    press(&mut app, KeyCode::KeyS);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<SaveSlot>().active.as_ref(),
        Some(&first_entry)
    );
    let loaded = app.world().resource::<RunSave>().0.clone();
    assert!(loaded.is_some());
    world.insert_resource(RunSave(loaded));
    interact_with(&mut world, bed);
    let new_save = override_dir.path();
    assert_ne!(new_save, first_entry);
    assert_eq!(
        fs::read_dir(&override_dir.0)
            .expect("override directory")
            .count(),
        3
    );
    app.update();
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Title);
    app.update();
    press(&mut app, KeyCode::KeyS);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Delete);
    assert!(new_save.exists());
    press(&mut app, KeyCode::Escape);
    assert!(new_save.exists());
    press(&mut app, KeyCode::Delete);
    assert!(new_save.exists());
    press(&mut app, KeyCode::Enter);
    assert!(!new_save.exists());
    assert!(first_entry.exists());
    assert_eq!(app.world().resource::<SaveSlot>().entries.len(), 2);
    assert_eq!(
        fs::read(default_file).expect("default save remains"),
        default_bytes
    );
    assert_eq!(
        fs::read_dir(&default_dir.0)
            .expect("default directory")
            .count(),
        1
    );
}

#[test]
fn bed_saves_coexist_and_loading_an_older_save_preserves_its_checkpoint() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let first = dir.path();
    let first_bytes = fs::read(&first).expect("first save");
    File::options()
        .write(true)
        .open(&first)
        .expect("open first save")
        .set_times(
            fs::FileTimes::new().set_modified(UNIX_EPOCH + std::time::Duration::from_secs(100)),
        )
        .expect("set first save time");
    world
        .entity_mut(player)
        .insert(crate::player::PlayerName("Other Player".into()));
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 2, test_items())
    );
    interact_with(&mut world, bed);
    let second = dir.path();
    assert_ne!(first, second);
    assert_eq!(fs::read(&first).expect("first save remains"), first_bytes);
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert_eq!(slot.entries.len(), 2);
    assert_eq!(slot.entries[0].path, second);
    assert_eq!(slot.entries[0].name.as_deref(), Some("Other Player"));
    assert_eq!(slot.entries[1].name.as_deref(), Some("Test Player"));
    let mut run = RunSave::default();
    assert!(slot.load_into(
        1,
        &mut run,
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    assert_eq!(slot.active.as_ref(), Some(&first));
    assert_eq!(
        run.checkpoint().expect("loaded save").checkpoint_bed,
        STARTING_TENT_BED
    );
    assert_eq!(
        run.checkpoint()
            .expect("loaded save")
            .inventory
            .count(ItemKind::Battery),
        0
    );
    world.insert_resource(run);
    world.entity_mut(player).insert(Dead);
    world
        .run_system_once(request_game_over)
        .expect("recovery system");
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("recovery checkpoint")
            .inventory
            .count(ItemKind::Battery),
        0
    );
}

#[test]
fn settings_and_saves_can_share_a_directory_without_overwriting_each_other() {
    use crate::config::{CONFIG_FILE_NAME, ConfigFile, load_vsync};

    let dir = TestDirectory::new();
    let path = dir.0.join(CONFIG_FILE_NAME);
    let config = ConfigFile(Some(path.clone()));
    config.save_vsync(true);
    let original = fs::read(&path).expect("initial settings");

    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    assert_eq!(fs::read(&path).expect("settings after bed save"), original);
    let save = dir.path();
    let snapshot = fs::read(&save).expect("bed save");

    config.save_vsync(false);
    let updated = fs::read(&path).expect("updated settings");
    assert_ne!(original, updated);
    assert_eq!(
        fs::read(&save).expect("save after settings change"),
        snapshot
    );
    crate::save_inspector::inspect(Some(&dir.0)).expect("inspect save beside settings");

    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert_eq!(slot.entries.len(), 1);
    assert!(slot.load_into(
        0,
        &mut RunSave::default(),
        test_items(),
        test_placements(),
        test_powers(),
        test_recipes(),
    ));
    slot.delete(0).expect("delete the only save");
    slot.refresh();
    assert!(!slot.available());
    assert!(!save.exists());
    assert_eq!(fs::read(&path).expect("settings after deletion"), updated);
    assert!(!load_vsync(Some(&path)));
}

#[test]
fn unreadable_saves_can_be_deleted_without_touching_other_files() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let valid = dir.path();
    let original = fs::read(&valid).expect("valid save");
    let garbage = dir.0.join("garbage-1.save");
    fs::write(&garbage, b"garbage").expect("garbage file");
    fs::write(dir.0.join("save.bin"), b"old layout").expect("legacy file");
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert_eq!(slot.entries.len(), 2);
    let bad = slot
        .entries
        .iter()
        .position(|entry| entry.path == garbage)
        .expect("unreadable entry");
    assert!(slot.entries[bad].name.is_none());
    let mut run = RunSave::default();
    assert!(!slot.load_into(
        bad,
        &mut run,
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    slot.delete(bad).expect("delete unreadable save");
    assert!(!garbage.exists());
    assert_eq!(fs::read(valid).expect("valid save remains"), original);
    assert!(dir.0.join("save.bin").exists());
    assert!(slot.load_into(
        0,
        &mut run,
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
}

#[test]
fn save_filename_collision_uses_increasing_suffixes() {
    let dir = TestDirectory::new();
    let first = next_save_path(&dir.0, "Test Player", 42);
    assert!(first.ends_with("Test Player-42.save"));
    fs::write(&first, b"first").expect("reserve first name");
    let second = next_save_path(&dir.0, "Test Player", 42);
    assert!(second.ends_with("Test Player-42-2.save"));
    fs::write(&second, b"second").expect("reserve second name");
    assert!(next_save_path(&dir.0, "Test Player", 42).ends_with("Test Player-42-3.save"));
}

#[test]
fn authored_ids_round_trip_and_removed_placements_do_not_revive_loot() {
    use crate::content::tests::{variant_enemies, variant_items, variant_placements};

    let items = variant_items();
    let enemies = variant_enemies(&items);
    let placements = variant_placements(&items, &enemies);
    let pickup = placements.pickups().next().expect("authored pickup");
    let (encounter, _) = placements
        .encounter_classes()
        .next()
        .expect("authored encounter");
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut added = read_save(&dir.path()).expect("checkpoint predates the placement");
    added
        .apply_catalogs(
            &items,
            &placements,
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("new placements permit old saves");
    assert!(
        !added.encounters.contains_key(&encounter),
        "no saved actor overrides its fresh spawn"
    );

    let mut bag = placements
        .stock(&items)
        .expect("starter stock")
        .get(crate::storage::ChestId::Gear)
        .clone();
    assert_eq!(
        world
            .actor_data_mut::<Equipment>()
            .equip(&mut bag, pickup.stack.item, 10, 5, &items),
        Ok(true)
    );
    world.resource_mut::<CollectedPickups>().0.insert(pickup.id);
    let dropped = world
        .spawn((
            pickup.stack,
            PickupArea(Area::Surface),
            Transform::from_xyz(5.0, 1.0, 4.0),
        ))
        .id();
    world.spawn((
        pickup.stack,
        Transform::default(),
        PlacedPickup {
            id: pickup.id,
            area: pickup.area,
        },
    ));
    world.spawn((
        encounter,
        EncounterClass::Disposable,
        Transform::default(),
        Health::new(0.0),
        Dead,
        CorpseLoot::empty(Area::Surface),
        ExperienceReward::new(82),
    ));
    interact_with(&mut world, bed);

    let mut saved = read_save(&dir.path()).expect("reload authored IDs");
    assert_eq!(saved.collected_pickups, BTreeSet::from([pickup.id]));
    assert_eq!(saved.pickups.len(), 1, "authored pickups are reconstructed");
    assert_eq!(saved.pickups[0].stack, pickup.stack);
    assert_eq!(
        saved.equipment.get(EquipmentSlot::MainHand),
        Some(pickup.stack.item)
    );
    assert!(saved.encounters[&encounter].actor.dead);
    assert!(!saved.corpse_loot.contains_key(&encounter));
    assert!(
        saved
            .apply_catalogs(
                test_items(),
                &placements,
                crate::content::test_powers(),
                crate::content::test_recipes()
            )
            .expect_err("dropped variants need their item definition")
            .contains("relay_pike")
    );
    assert!(world.despawn(dropped));
    world.actor_data_mut::<Equipment>().slots.clear();
    interact_with(&mut world, bed);

    let mut saved = read_save(&dir.path()).expect("checkpoint after removing the dropped pickup");
    saved
        .apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("removed placements do not invalidate the checkpoint");
    assert!(!saved.encounters.contains_key(&encounter));
    assert!(saved.collected_pickups.contains(&pickup.id));
}

#[test]
fn loading_after_balance_changes_returns_gear_and_uses_the_new_actor_maximum() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world
        .actor_data_mut::<Equipment>()
        .slots
        .insert(EquipmentSlot::Body, ItemKind::FieldArmor);
    interact_with(&mut world, bed);
    let mut saved = read_save(&dir.path()).expect("read pre-edit checkpoint");
    let text = include_str!("../../data/items/catalog.item.ron").replace(
        "slot: Body, defense: 2, minimum_strength: 1",
        "slot: Body, defense: 2, minimum_strength: 50",
    );
    let items: Items = ron::from_str(&text).expect("updated RON parses");
    saved
        .apply_catalogs(
            &items,
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("gear can go into the bag");
    assert!(saved.equipment.get(EquipmentSlot::Body).is_none());
    assert_eq!(saved.inventory.count(ItemKind::FieldArmor), 1);

    let (mut rebuilt, _, _, dead_roach) = bed_world(dir.path());
    let worm = encounter_entity(
        &mut rebuilt,
        crate::content::ContentId::new("cave_first_worm"),
    );
    let mut health = rebuilt.get_mut::<Health>(worm).expect("worm health");
    let new_maximum = health.maximum() + 10.0;
    health.set_maximum(new_maximum);
    health.set_current(1.0);
    rebuilt.insert_resource(RunSave(Some(Arc::new(saved))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("apply saved health");
    let health = rebuilt.get::<Health>(worm).expect("worm health");
    assert_eq!(health.current(), health.maximum());
    assert!(rebuilt.get::<Dead>(dead_roach).is_some());
    assert!(
        rebuilt
            .get::<CorpseLoot>(dead_roach)
            .expect("saved corpse")
            .is_empty()
    );
}

#[test]
fn current_save_fully_heals_nemi_or_keeps_her_defeated() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    interact_with(&mut world, bed);
    let path = dir.path();
    let mut checkpoint = read_save(&path).expect("fixture checkpoint");
    for dead in [false, true] {
        checkpoint
            .npcs
            .get_mut(&NpcId::Nemi)
            .expect("Nemi")
            .actor
            .dead = dead;
        write_save(&path, &checkpoint).expect("write the current format");
        let loaded = read_save(&path).expect("current save still loads");
        let (mut rebuilt, _, _, _) = bed_world(path.clone());
        let keeper = rebuilt
            .query_filtered::<Entity, With<Nemi>>()
            .single(&rebuilt)
            .expect("keeper");
        rebuilt
            .get_mut::<Health>(keeper)
            .expect("Nemi health")
            .set_current(1.0);
        rebuilt.insert_resource(RunSave(Some(Arc::new(loaded))));
        rebuilt
            .run_system_once(restore_actors)
            .expect("restore Nemi");
        let health = rebuilt.get::<Health>(keeper).expect("Nemi health");
        assert_eq!(health.current(), if dead { 0.0 } else { health.maximum() });
        assert_eq!(rebuilt.get::<Dead>(keeper).is_some(), dead);
    }
}

#[test]
fn nemi_pose_and_flee_state_survive_save_and_restore() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let position = Vec3::new(4.0, 1.0, 9.0);
    world
        .get_mut::<Transform>(nemi)
        .expect("Nemi pose")
        .translation = position;
    world
        .get_mut::<Health>(nemi)
        .expect("Nemi health")
        .set_current(1.0);
    world
        .get_mut::<FleeState>(nemi)
        .expect("Nemi flee state")
        .set_residence(Vec3::new(8.0, 0.0, 3.0), None);
    let expected = serde_json::to_value(
        world
            .get::<FleeState>(nemi)
            .expect("Nemi flee state")
            .snapshot(),
    )
    .expect("serialize flee state");
    interact_with(&mut world, bed);
    let checkpoint = read_save(&dir.path()).expect("read checkpoint");
    let (mut rebuilt, _, _, _) = bed_world(dir.path());
    let restored = rebuilt
        .query_filtered::<Entity, With<Nemi>>()
        .single(&rebuilt)
        .expect("Nemi");
    rebuilt.insert_resource(RunSave(Some(Arc::new(checkpoint))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore Nemi");
    assert_eq!(
        rebuilt
            .get::<Transform>(restored)
            .expect("Nemi pose")
            .translation,
        position
    );
    let actual = serde_json::to_value(
        rebuilt
            .get::<FleeState>(restored)
            .expect("Nemi flee state")
            .snapshot(),
    )
    .expect("serialize flee state");
    assert_eq!(actual, expected);
    let health = rebuilt.get::<Health>(restored).expect("Nemi health");
    assert_eq!(health.current(), health.maximum());
}

#[test]
fn checkpoint_preserves_the_keys_and_chambers_of_identical_muskets() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let mut bag = Inventory::default();
    assert!(bag.add(ItemKind::MethanePouch, 3, test_items()));
    let item = ItemKind::MethaneMusket;
    assert!(bag.deposit(item, 2, 1, test_items()));
    let mut equipment = Equipment::default();
    equipment
        .equip(&mut bag, ItemKind::MethaneMusket, 5, 5, test_items())
        .expect("equip a loaded musket");
    assert!(equipment.is_loaded(EquipmentSlot::MainHand));
    // The menu loads one remaining bag copy without changing its quantity.
    assert!(bag.remove(ItemKind::MethanePouch, 1));
    let key = bag.entries_of(item).next().expect("remaining musket").key;
    bag.set_loaded(key, true, test_items());
    assert!(bag.add(item, 1, test_items()));
    let loaded_key = bag
        .entries()
        .find(|entry| entry.item == item && entry.loaded())
        .expect("loaded bag copy")
        .key;
    let empty_key = bag
        .entries()
        .find(|entry| entry.item == item && !entry.loaded())
        .expect("empty bag copy")
        .key;
    let mut chests = world.resource_mut::<ChestStorage>();
    let lamp = chests.get_mut(ChestId::Lamp);
    assert!(bag.transfer_entry(lamp, loaded_key, 1));
    assert!(bag.transfer_entry(lamp, empty_key, 1));
    assert!(bag.deposit(item, 2, 1, test_items()));
    let expected_bag = bag.clone();
    let expected_lamp = lamp.clone();
    world.set_player_data((bag, equipment));
    assert!(
        world
            .resource_mut::<WeaponRackStorage>()
            .deposit(ItemKind::MethaneMusket, true)
    );
    interact_with(&mut world, bed);
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let mut run = RunSave::default();
    assert!(slot.load_into(
        0,
        &mut run,
        test_items(),
        test_placements(),
        test_powers(),
        test_recipes()
    ));
    let saved = run.checkpoint().expect("loaded checkpoint");
    assert_eq!(saved.inventory, expected_bag);
    assert!(saved.inventory.entry(loaded_key).is_none());
    assert!(saved.inventory.entry(empty_key).is_none());
    assert_eq!(saved.inventory.count(ItemKind::MethanePouch), 2);
    assert_eq!(
        saved.equipment.get(EquipmentSlot::MainHand),
        Some(ItemKind::MethaneMusket)
    );
    assert!(saved.equipment.is_loaded(EquipmentSlot::MainHand));
    let lamp = saved.chests.get(ChestId::Lamp);
    assert_eq!(lamp, &expected_lamp);
    assert_eq!(lamp.count(item), 2);
    assert_eq!(lamp.loaded_count(ItemKind::MethaneMusket), 1);
    assert_eq!(
        saved.weapon_rack.slots,
        [Some(ItemKind::MethaneMusket), None]
    );
    assert_eq!(saved.weapon_rack.loaded, [true, false]);
}

#[test]
fn loading_a_checkpoint_rejects_counted_weapons_and_loaded_armor() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let path = dir.path();
    let saved = read_save(&path).expect("baseline checkpoint");
    let items = test_items();
    for (original_kind, invalid_kind, loaded, error) in [
        (ItemKind::Battery, ItemKind::MethaneMusket, 0, "entry shape"),
        (
            ItemKind::MethaneMusket,
            ItemKind::FieldArmor,
            1,
            "chamber state",
        ),
    ] {
        let mut invalid = saved.clone();
        assert!(invalid.inventory.deposit(original_kind, 1, loaded, items));
        invalid
            .inventory
            .entries
            .last_mut()
            .expect("saved entry")
            .item = invalid_kind;
        write_save(&path, &invalid).expect("catalog-independent serialization");
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        let mut run = RunSave::default();
        assert!(!slot.load_into(
            0,
            &mut run,
            items,
            test_placements(),
            test_powers(),
            test_recipes()
        ));
        assert!(slot.error().is_some_and(|message| message.contains(error)));
        assert!(run.checkpoint().is_none());
    }
}

#[test]
fn checkpoint_round_trips_caravan_casualties_and_poses() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::CaravanArrived);
    let position = Vec3::new(-25.0, 0.0, 18.0);
    world.spawn((
        NpcId::Tovan,
        Transform::from_translation(position),
        Health::new(0.0),
        Dead,
        FleeState::civilian(),
    ));
    let isera = world
        .spawn((
            NpcId::Isera,
            Transform::default(),
            Health::new(64.0),
            FleeState::civilian(),
        ))
        .id();
    world
        .get_mut::<Health>(isera)
        .expect("Isera health")
        .set_current(1.0);
    interact_with(&mut world, bed);
    let checkpoint = read_save(&dir.path()).expect("read checkpoint");
    let inspection = crate::save_inspector::inspect(Some(&dir.path())).expect("inspect caravan");
    assert_eq!(
        inspection["npcs"][NpcId::Tovan.key()]["actor"]["dead"],
        true
    );
    assert_eq!(
        inspection["npcs"][NpcId::Isera.key()]["actor"]["dead"],
        false
    );
    assert_eq!(checkpoint.player_name, "Test Player");
    let tovan = checkpoint
        .caravan_speaker(NpcId::Tovan)
        .expect("Tovan checkpoint");
    assert_eq!(tovan.actor.position, position.to_array());
    assert!(tovan.actor.dead);
    assert!(
        !checkpoint
            .caravan_speaker(NpcId::Isera)
            .expect("Isera checkpoint")
            .actor
            .dead
    );
}

#[test]
fn checkpoint_round_trips_a_dead_auditor_at_the_overlook() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let position = Vec3::new(-115.0, 9.5, 70.0);
    world.spawn((
        NpcId::Auditor,
        Transform::from_translation(position),
        Health::new(0.0),
        Dead,
        FleeState::civilian(),
    ));
    interact_with(&mut world, bed);
    let checkpoint = read_save(&dir.path()).expect("read checkpoint");
    let inspection = crate::save_inspector::inspect(Some(&dir.path())).expect("inspect auditor");
    assert_eq!(
        inspection["npcs"][NpcId::Auditor.key()]["actor"]["dead"],
        true
    );
    let auditor = checkpoint
        .caravan_speaker(NpcId::Auditor)
        .expect("auditor checkpoint");
    assert_eq!(auditor.actor.position, position.to_array());
    assert!(auditor.actor.dead);

    // Loading that checkpoint restores the dead auditor instead of
    // leaving the freshly spawned living one standing at the overlook.
    let (mut rebuilt, _, _, _) = bed_world(dir.path());
    let restored = rebuilt
        .spawn((
            NpcId::Auditor,
            Transform::from_translation(Vec3::ZERO),
            Health::new(64.0),
            FleeState::civilian(),
        ))
        .id();
    rebuilt.insert_resource(RunSave(Some(Arc::new(checkpoint))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore auditor");
    assert_eq!(
        rebuilt
            .get::<Transform>(restored)
            .expect("auditor pose")
            .translation,
        position
    );
    assert_eq!(
        rebuilt
            .get::<Health>(restored)
            .expect("auditor health")
            .current(),
        0.0
    );
    assert!(rebuilt.get::<Dead>(restored).is_some());
}

#[test]
fn bed_is_the_only_save_target_and_the_latest_save_restores_world_progress() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, corpse) = bed_world(dir.path());
    interact_with(&mut world, player);
    assert!(!dir.path().exists());
    assert_eq!(
        world
            .get::<Health>(player)
            .expect("player health")
            .current(),
        21.0
    );
    interact_with(&mut world, bed);
    assert_eq!(
        world
            .get::<Health>(player)
            .expect("player health")
            .current(),
        AttributeRanks::default().effects().health
    );

    let journal = &mut *world.resource_mut::<QuestJournal>();
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        journal.record(action);
    }
    let mut inventory = Inventory::default();
    assert!(inventory.add(ItemKind::Scrap, 3, test_items()));
    assert!(inventory.add(ItemKind::FieldArmor, 1, test_items()));
    world
        .actor_data_mut::<Equipment>()
        .equip(&mut inventory, ItemKind::FieldArmor, 10, 5, test_items())
        .expect("equip armor");
    world.set_player_data(inventory);
    let lamp = world
        .resource_mut::<ChestStorage>()
        .into_inner()
        .get_mut(ChestId::Lamp);
    assert!(lamp.remove(ItemKind::Battery, 1));
    let dropped_at = Vec3::new(5.0, -1.25, -8.0);
    world.spawn((
        Pickup {
            item: ItemKind::Battery,
            quantity: 1,
        },
        PickupArea(Area::Surface),
        Transform::from_translation(dropped_at),
    ));
    interact_with(&mut world, bed);

    let slot = SaveSlot::open(Some(dir.0.clone()));
    let mut restarted = RunSave::default();
    let mut slot = slot;
    assert!(slot.load_into(
        0,
        &mut restarted,
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    let save = restarted.checkpoint().expect("saved run");
    assert_eq!(save.inventory.count(ItemKind::Scrap), 3);
    assert_eq!(
        save.equipment.get(EquipmentSlot::Body),
        Some(ItemKind::FieldArmor)
    );
    assert_eq!(save.chests.get(ChestId::Lamp).count(ItemKind::Battery), 1);
    assert_eq!(save.pickups[0].position, dropped_at.to_array());
    assert_eq!(save.pickups[0].area, Area::Surface);
    assert_eq!(save.pickups[0].stack.quantity, 1);
    assert!(
        save.encounters
            .contains_key(&EncounterId::Added(crate::content::ContentId::new(
                "relay_roach"
            )))
    );

    let catalog =
        ron::from_str(include_str!("../../data/quests/catalog.quest.ron")).expect("quest catalog");
    let journal = QuestJournal::from_snapshot(catalog, WorldLayout::Campaign, &save.journal)
        .expect("saved quest progress");
    assert!(journal.beacon_powered());
    assert!(journal.has_occurred(QuestAction::RecoveredCore));
    world.insert_resource(journal);
    world.insert_resource(restarted);
    let core = world.spawn(Target::Core).id();
    world
        .get_mut::<Health>(corpse)
        .expect("roach health")
        .restore();
    world
        .get_mut::<CorpseLoot>(corpse)
        .expect("roach loot")
        .stacks = vec![Pickup {
        item: ItemKind::RoachMeat,
        quantity: 1,
    }];
    world
        .run_system_once(restore_actors)
        .expect("restore actors");
    assert!(world.get_entity(core).is_err());
    assert!(world.get::<Dead>(corpse).is_some());
    assert!(world.get::<Collider>(corpse).is_none());
    assert!(
        world
            .get::<CorpseLoot>(corpse)
            .expect("roach loot")
            .is_empty()
    );
}

#[test]
fn failed_write_preserves_slot_checkpoint_and_health() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let previous_file = fs::read(dir.path()).expect("first save");
    let previous_checkpoint = world.resource::<RunSave>().0.clone().expect("checkpoint");
    let previous_day = world.resource::<RespawnClock>().day;

    let bad_destination = dir.0.join("directory");
    fs::write(&bad_destination, b"block").expect("file blocks directory creation");
    world.resource_mut::<SaveSlot>().directory = Some(bad_destination);
    world
        .get_mut::<Health>(player)
        .expect("player health")
        .set_current(19.0);
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Scrap, 2, test_items())
    );
    interact_with(&mut world, bed);
    let active = world
        .resource::<RunSave>()
        .0
        .as_ref()
        .expect("retained checkpoint");
    assert!(Arc::ptr_eq(active, &previous_checkpoint));
    assert_eq!(active.checkpoint_bed, STARTING_TENT_BED);
    assert_eq!(world.resource::<RespawnClock>().day, previous_day);
    assert_eq!(fs::read(dir.path()).expect("previous save"), previous_file);
    assert_eq!(
        world
            .get::<Health>(player)
            .expect("player health")
            .current(),
        19.0
    );
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(fs::read_dir(&dir.0).expect("test directory").count(), 2);
}

#[test]
fn death_takes_priority_over_a_bed_request() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let previous = fs::read(dir.path()).expect("bed save");
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 2, test_items())
    );
    world.entity_mut(player).insert(Dead);
    world
        .run_system_once(request_game_over)
        .expect("death recovery");
    interact_with(&mut world, bed);
    assert!(matches!(
        *world.resource::<NextState<GameState>>(),
        NextState::Pending(GameState::GameOver)
    ));
    assert_eq!(fs::read(dir.path()).expect("retained save"), previous);
    let save = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("retained checkpoint");
    assert_eq!(save.inventory.count(ItemKind::Battery), 0);
}

#[test]
fn save_with_unsupported_version_or_truncated_payload_is_unavailable() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut bytes = fs::read(&file).expect("read bed save");
    bytes[4..6].copy_from_slice(&(SAVE_FORMAT_VERSION - 1).to_le_bytes());
    fs::write(&file, bytes).expect("write previous-version bed save header");
    let error = read_save(&file).err().expect("previous version rejected");
    assert_eq!(error.to_string(), "Invalid or unsupported save header");
    let slot = SaveSlot::open(Some(dir.0.clone()));
    assert!(slot.available());
    assert!(slot.entries[0].name.is_none());

    for truncated in [&HEADER[..HEADER.len() - 1], HEADER] {
        fs::write(&file, truncated).expect("write truncated save");
        let slot = SaveSlot::open(Some(dir.0.clone()));
        assert!(slot.entries[0].name.is_none());
    }
}

#[test]
fn learned_recipes_survive_save_round_trip() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let learned = ContentId::new("healing_potion");
    let unlearned = ContentId::new("other_recipe");
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(learned);
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("reload save with recipes");
    assert!(saved.recipes.knows(learned));
    assert!(!saved.recipes.knows(unlearned));
}

#[test]
fn a_meal_benefits_both_pools_survives_loading_and_ends_on_sleep() {
    use crate::{combat::Uumma, headless::playing_game};

    let dir = TestDirectory::new();
    let mut app = playing_game();
    let soup = ItemKind::parse("worm_shroom_soup").expect("shipped soup item");
    let world = app.world_mut();
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));
    world.actor_data_mut::<crate::player::PlayerName>().0 = "Meal Test".into();
    world.set_player_data(
        AttributeRanks::default()
            .with_rank(AttributeId::Vitality, 17)
            .with_rank(AttributeId::Focus, 15),
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(soup, 2, test_items())
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Mycelium, 2, test_items())
    );
    let bed = crate::headless_harness::tent_bed(world);
    world.write_message(SaveAtBed(bed));
    app.update();

    let world = app.world_mut();
    let base = world.actor_data::<AttributeRanks>().effects();
    let health = base.health / 2.0;
    let uumma = base.uumma / 2.0;
    world.actor_data_mut::<Health>().set_current(health);
    world.actor_data_mut::<Uumma>().set_current(uumma);
    world.resource_mut::<Time<Virtual>>().pause();
    eat_from_inventory(&mut app, soup);
    let world = app.world_mut();
    assert_eq!(world.actor_data::<Health>().current(), health);
    assert_eq!(world.actor_data::<Uumma>().current(), uumma);
    assert_eq!(world.actor_data::<Inventory>().count(soup), 1);
    assert_food_pools(world, soup);
    world.resource_mut::<Time<Virtual>>().unpause();

    let meal = *world.actor_data::<Meal>();
    let day = world.resource::<RespawnClock>().day();
    let file = save_midday_meal_fixture(world, &dir);
    load_meal_fixture(&mut app, &dir, &file);
    assert_eq!(*app.world().actor_data::<Meal>(), meal);
    assert_eq!(app.world().resource::<RespawnClock>().day(), day);
    assert_food_pools(app.world(), soup);
    assert_refuses_food(&mut app, ItemKind::Mycelium, 2);
    assert_eq!(*app.world().actor_data::<Meal>(), meal);
    assert_food_pools(app.world(), soup);

    sleep_via_menu(&mut app, "Sleep");
    assert_eq!(app.world().resource::<RespawnClock>().day(), day + 1);
    assert_eq!(*app.world().actor_data::<Meal>(), Meal::default());
    assert_eq!(app.world().actor_data::<Health>().maximum(), base.health);
    assert_eq!(
        app.world().actor_data::<Uumma>().rate(),
        base.uumma_per_second
    );
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("midday checkpoint")
            .meal,
        meal
    );

    eat_from_inventory(&mut app, ItemKind::Mycelium);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::Mycelium),
        1
    );
    assert_food_pools(app.world(), ItemKind::Mycelium);
    assert_refuses_food(&mut app, soup, 1);
    assert_food_pools(app.world(), ItemKind::Mycelium);

    sleep_via_menu(&mut app, "Sleep and Save");
    assert_eq!(app.world().resource::<RespawnClock>().day(), day + 2);
    assert_eq!(*app.world().actor_data::<Meal>(), Meal::default());
    assert_eq!(
        app.world().actor_data::<Uumma>().rate(),
        base.uumma_per_second
    );
    let path = app
        .world()
        .resource::<SaveSlot>()
        .active
        .as_ref()
        .expect("morning checkpoint");
    let morning = read_save(path).expect("read morning checkpoint");
    assert_eq!(morning.meal, Meal::default());
    assert_eq!(morning.inventory.count(ItemKind::Mycelium), 1);
}

fn eat_from_inventory(app: &mut App, item: ItemKind) {
    use crate::ui::{
        inventory_ui::{InventoryAction, InventoryRow},
        menu_ui::MenuTab,
    };

    app.world_mut()
        .resource_mut::<PlayerMenu>()
        .show(MenuTab::Inventory);
    app.update();
    let world = app.world_mut();
    let mut actions = world.query::<(Entity, &InventoryAction)>();
    let row = actions
        .iter(world)
        .find(|(_, action)| matches!(action, InventoryAction::Select(InventoryRow::Bag(kind, _)) if *kind == item))
        .expect("food row")
        .0;
    let eat = actions
        .iter(world)
        .find(|(_, action)| **action == InventoryAction::Eat)
        .expect("Eat button")
        .0;
    click(world, row);
    app.update();
    let world = app.world_mut();
    assert_ne!(
        world.get::<Node>(eat).expect("Eat button layout").display,
        Display::None
    );
    click(world, eat);
    app.update();
}

fn click(world: &mut World, entity: Entity) {
    // Pointer events bubble up the UI hierarchy and stop at a Window.
    let window = world.spawn(Window::default()).id();
    let camera = world.spawn_empty().id();
    world.trigger(crate::interaction::pointer_click(entity, window, camera));
    world.flush();
    world.despawn(window);
    world.despawn(camera);
}

fn assert_food_pools(world: &World, item: ItemKind) {
    use crate::{
        combat::{HealthRecovery, Uumma},
        food::PoolBonus,
    };

    let effects = test_items()[item].food_effects().expect("food has effects");
    let base = world.actor_data::<AttributeRanks>().effects();
    let maximum = match effects.health {
        Some(PoolBonus::Fortify(points)) => base.health + f64::from(points),
        None if item == ItemKind::Mycelium => base.health,
        _ => panic!("the soup must fortify health"),
    };
    let Some(PoolBonus::Quicken(rate)) = effects.uumma else {
        panic!("soup and mycelium must quicken Uumma recovery");
    };
    assert_eq!(world.actor_data::<Meal>().effects(), effects);
    assert_eq!(world.actor_data::<Health>().maximum(), maximum);
    assert_eq!(
        world.actor_data::<HealthRecovery>().rate(),
        base.health_per_second
    );
    assert_eq!(
        world.actor_data::<Uumma>().tuning(),
        (base.uumma, base.uumma_per_second + rate)
    );
}

fn assert_refuses_food(app: &mut App, item: ItemKind, quantity: u32) {
    eat_from_inventory(app, item);
    assert_eq!(
        app.world().resource::<InventoryNotice>().0,
        "You've already eaten today."
    );
    assert_eq!(app.world().actor_data::<Inventory>().count(item), quantity);
}

fn save_midday_meal_fixture(world: &World, dir: &TestDirectory) -> PathBuf {
    // The only in-game save sleeps first. Use its world snapshot with the
    // live meal and bag to test a checkpoint taken before the next sleep.
    let mut snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed checkpoint")
        .clone();
    snapshot.meal = *world.actor_data::<Meal>();
    snapshot.inventory = world.actor_data::<Inventory>().clone();
    let file = dir.0.join("midday.save");
    write_save(&file, &snapshot).expect("write midday checkpoint");
    file
}

fn load_meal_fixture(app: &mut App, dir: &TestDirectory, path: &Path) {
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let index = slot
        .entries
        .iter()
        .position(|entry| entry.path == path)
        .expect("midday entry");
    let world = app.world_mut();
    assert!(slot.load_into(
        index,
        &mut world.resource_mut::<RunSave>(),
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    world.insert_resource(slot);
    world
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    crate::headless::step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

fn sleep_via_menu(app: &mut App, label: &str) {
    crate::headless_harness::tap_key(app, KeyCode::Escape, "");
    assert!(!app.world().resource::<PlayerMenu>().is_open());
    crate::headless_harness::place_player(app, Vec3::new(9.45, 0.08, -3.55));
    crate::headless_harness::tap_key(app, KeyCode::KeyE, "e");
    let world = app.world_mut();
    assert_eq!(
        *world.resource::<State<GameState>>().get(),
        GameState::SleepMenu
    );
    let button = world
        .query::<(&Text, &ChildOf)>()
        .iter(world)
        .find_map(|(text, child)| (text.0 == label).then_some(child.parent()))
        .expect("sleep option");
    click(world, button);
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Sleeping
    );
    crate::headless::step_until(app, 300, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
}

#[test]
fn loading_rejects_unknown_recipes_without_replacing_checkpoint() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(ContentId::new("methane_pouch"));
    interact_with(&mut world, bed);
    let mut snapshot = read_save(&dir.path()).expect("valid checkpoint");
    snapshot.recipes.learn(ContentId::new("removed_recipe"));
    let invalid_path = dir.0.join("removed-recipe.save");
    write_save(&invalid_path, &snapshot).expect("write structurally valid save");
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let index = slot
        .entries
        .iter()
        .position(|entry| entry.path == invalid_path)
        .expect("invalid catalog reference appears in picker");
    let mut run = RunSave(world.resource::<RunSave>().0.clone());
    assert!(!slot.load_into(
        index,
        &mut run,
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes()
    ));
    assert!(slot.error().expect("load error").contains("removed_recipe"));
    let known = &run.checkpoint().expect("old checkpoint retained").recipes;
    assert!(known.knows(ContentId::new("methane_pouch")));
    assert!(!known.knows(ContentId::new("removed_recipe")));
}

#[test]
fn inspector_create_rejects_unknown_recipe_ids() {
    let dir = TestDirectory::new();
    let input = dir.0.join("unknown-recipe.json");
    let output = dir.0.join("unknown-recipe.save");
    let fixture = INSPECTOR_JSON.replace(
        "\"recipes\": [\"methane_pouch\"]",
        "\"recipes\": [\"removed_recipe\"]",
    );
    assert_ne!(
        fixture, INSPECTOR_JSON,
        "fixture contains the learned recipe"
    );
    fs::write(&input, fixture).expect("write modified fixture");
    let error = crate::save_inspector::create(&input, &output)
        .expect_err("unknown recipe must not be written");
    assert!(error.to_string().contains("removed_recipe"), "{error}");
    assert!(!output.exists());
}

#[test]
fn known_and_active_powers_survive_save_round_trip() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let heal = ContentId::new("heal");
    let bolt = ContentId::new("crystal_bolt");
    world.insert_resource(test_items().clone());
    world.insert_resource(crate::content::test_powers().clone());
    world.init_resource::<crate::inventory::InventoryNotice>();
    world.add_observer(crate::inventory::read_manual);
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::HealManual, 1, test_items())
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::CrystalBoltManual, 1, test_items())
    );
    for item in [ItemKind::HealManual, ItemKind::CrystalBoltManual] {
        let key = world
            .actor_data::<Inventory>()
            .entries_of(item)
            .next()
            .expect("manual")
            .key;
        world.trigger(crate::inventory::ReadManual(key));
    }
    {
        let mut powers = world.actor_data_mut::<KnownPowers>();
        powers.set_active(Some(bolt)).expect("learned power");
    }
    interact_with(&mut world, bed);
    let mut saved = read_save(&dir.path()).expect("reload save with powers");
    saved
        .apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("validate saved powers");
    let restored = saved.player_powers();
    assert!(restored.knows(heal));
    assert!(restored.knows(bolt));
    assert_eq!(restored.active(), Some(bolt));
}

#[test]
fn checkpoint_keeps_an_empty_consumable_selection_and_rejects_invalid_kinds() {
    use crate::inventory::{EquippedConsumable, SelectConsumable, select_consumable};

    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let potion = ItemKind::HealingPotion;
    world.insert_resource(test_items().clone());
    world.add_observer(select_consumable);
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(potion, 1, test_items())
    );
    world.trigger(SelectConsumable(Some(potion)));
    assert_eq!(
        world.actor_data::<EquippedConsumable>().kind(),
        Some(potion)
    );
    assert!(world.actor_data_mut::<Inventory>().remove(potion, 1));
    interact_with(&mut world, bed);

    let mut snapshot = read_save(&dir.path()).expect("read bed checkpoint");
    let mut run = RunSave::default();
    let load = |path: &Path, run: &mut RunSave| {
        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        let index = slot
            .entries
            .iter()
            .position(|entry| entry.path == path)
            .expect("checkpoint entry");
        let loaded = slot.load_into(
            index,
            run,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        );
        (loaded, slot)
    };
    let path = world
        .resource::<SaveSlot>()
        .active
        .as_ref()
        .expect("bed checkpoint path");
    assert!(load(path, &mut run).0);
    let saved = run.checkpoint().expect("loaded checkpoint");
    assert_eq!(saved.equipped_consumable, Some(potion));
    assert_eq!(saved.inventory.count(potion), 0);

    let removed = ItemKind::parse("removed_consumable").expect("valid item ID");
    for invalid in [removed, ItemKind::Scrap] {
        snapshot.equipped_consumable = Some(invalid);
        let path = dir.0.join(format!("{invalid}.save"));
        write_save(&path, &snapshot).expect("write structurally valid checkpoint");
        let (loaded, slot) = load(&path, &mut run);
        assert!(!loaded);
        assert!(slot.error().expect("load error").contains(invalid.as_str()));
        assert_eq!(
            run.checkpoint()
                .expect("previous checkpoint")
                .equipped_consumable,
            Some(potion)
        );
    }
}

#[test]
fn bed_save_preserves_the_chosen_background() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.entity_mut(player).insert(BackgroundId::Guard);
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read the background save");
    assert_eq!(saved.background, Some(BackgroundId::Guard));
    let data = crate::save_inspector::inspect(Some(&dir.path())).expect("inspect background save");
    assert_eq!(data["background"], "guard");
}

#[test]
fn discovered_locations_survive_bed_save_and_reload() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let nest = ContentId::new("worm_nest");
    assert_eq!(
        world.actor_data::<DiscoveredLocations>().0,
        BTreeSet::from([ContentId::new("nivalis")])
    );
    world.actor_data_mut::<DiscoveredLocations>().0.insert(nest);
    world.actor_data_mut::<LastDiscovery>().0 = Some(nest);
    interact_with(&mut world, bed);
    assert_eq!(world.actor_data::<LastDiscovery>().0, None);
    world
        .actor_data_mut::<DiscoveredLocations>()
        .0
        .insert(ContentId::new("old_relay"));
    let saved = read_save(&dir.path()).expect("reload saved discoveries");
    assert_eq!(
        saved.discovered_locations.0,
        BTreeSet::from([ContentId::new("nivalis"), nest])
    );
}

#[test]
fn bed_save_restores_ranks_points_and_full_derived_pools() {
    use crate::{combat::Uumma, player::Stamina};

    let dir = TestDirectory::new();
    let file = dir.path();
    let (mut world, bed, player, _) = bed_world(file.clone());
    let ranks = AttributeRanks::default()
        .with_rank(AttributeId::Vitality, 12)
        .with_rank(AttributeId::Endurance, 10)
        .with_rank(AttributeId::Focus, 8);
    let progress = CharacterProgress {
        level: crate::level::Level::new(8).expect("valid test level"),
        unspent: 9,
    };
    let xp = Experience(41);
    world
        .entity_mut(player)
        .insert((ranks.clone(), progress, xp));
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read the saved progression");
    let restored = world.spawn((
        Player::default(),
        saved.progression.player_components(saved.meal),
        saved.player_experience(),
    ));
    assert_eq!(restored.get::<AttributeRanks>(), Some(&ranks));
    assert_eq!(restored.get::<CharacterProgress>(), Some(&progress));
    assert_eq!(restored.get::<Experience>(), Some(&xp));
    assert_eq!(
        restored.get::<Health>().expect("derived health").current(),
        108.0
    );
    assert_eq!(
        restored.get::<Stamina>().expect("derived stamina").tuning(),
        (100.0, 25.0)
    );
    assert_eq!(
        restored
            .get::<Stamina>()
            .expect("derived stamina")
            .fraction(),
        1.0
    );
    let pool = restored.get::<Uumma>().expect("derived uumma");
    assert_eq!((pool.current(), pool.maximum()), (92.0, 92.0));
    assert!(
        (pool.rate() - 4.6).abs() < 1e-9,
        "uumma rate for Focus 8 restores to 4.6/s, got {}",
        pool.rate()
    );
    assert_eq!(
        restored
            .get::<AttributeRanks>()
            .expect("restored ranks")
            .rank(AttributeId::Focus),
        8
    );
}

#[test]
fn current_save_restores_nemi_credit_but_not_disposable_credit() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, corpse) = bed_world(dir.path());
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let worm = world
        .query::<(Entity, &EncounterId)>()
        .iter(&world)
        .find_map(|(entity, id)| {
            (*id == EncounterId::Added(crate::content::ContentId::new("near_trail_worm")))
                .then_some(entity)
        })
        .expect("near trail encounter");
    for actor in [nemi, worm, corpse] {
        world
            .get_mut::<ExperienceReward>(actor)
            .expect("actor XP")
            .player_contributed = true;
    }
    interact_with(&mut world, bed);
    let loaded = read_save(&dir.path()).expect("valid XP checkpoint");
    world.insert_resource(RunSave(Some(Arc::new(loaded))));
    for actor in [nemi, worm] {
        world
            .get_mut::<ExperienceReward>(actor)
            .expect("actor XP")
            .player_contributed = false;
    }
    world
        .run_system_once(restore_actors)
        .expect("restore actors");
    for (actor, credited) in [(nemi, true), (worm, false), (corpse, false)] {
        assert_eq!(
            world
                .get::<ExperienceReward>(actor)
                .expect("actor XP")
                .player_contributed,
            credited
        );
    }
}

#[test]
fn consequential_placement_deaths_do_not_start_the_renewal_clock() {
    let dir = TestDirectory::new();
    let (mut world, _, _, _) =
        bed_world_with_placements(dir.path(), crate::content::test_consequential_placements());
    world.init_resource::<Messages<ActorDefeated>>();
    let individual = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let population = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("far_trail_worm")),
    );
    world.resource_mut::<RespawnClock>().day = 3;

    world.write_message(ActorDefeated(individual));
    world
        .run_system_once(record_disposable_deaths)
        .expect("death clock system");
    assert_eq!(world.resource::<RespawnClock>().surface_last_kill, None);

    world.write_message(ActorDefeated(population));
    world
        .run_system_once(record_disposable_deaths)
        .expect("death clock system");
    assert_eq!(world.resource::<RespawnClock>().surface_last_kill, Some(3));
}

#[test]
fn due_area_sleep_heals_consequential_placement_and_preserves_pose_and_credit() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
    let individual = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let population = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("far_trail_worm")),
    );
    let pose = Vec3::new(1.5, 2.0, -2.5);
    world
        .get_mut::<Health>(individual)
        .expect("individual health")
        .set_current(21.0);
    world
        .get_mut::<Transform>(individual)
        .expect("individual pose")
        .translation = pose;
    world
        .get_mut::<ExperienceReward>(individual)
        .expect("individual reward")
        .player_contributed = true;
    world
        .get_mut::<Health>(population)
        .expect("population health")
        .set_current(1.0);
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.surface_last_kill = Some(0);
    }

    interact_with(&mut world, bed);
    let healed = world.get::<Health>(individual).expect("individual health");
    assert_eq!(healed.current(), healed.maximum());
    let snapshot = read_save(&dir.path()).expect("due-area save");
    assert!(
        !snapshot.encounters[&EncounterId::Added(ContentId::new("near_trail_worm"))]
            .actor
            .dead
    );
    assert!(
        !snapshot
            .encounters
            .contains_key(&EncounterId::Added(ContentId::new("far_trail_worm")))
    );
    assert!(
        snapshot
            .experience
            .encounter_contributions
            .contains(&EncounterId::Added(ContentId::new("near_trail_worm")))
    );
    assert!(
        !snapshot
            .corpse_loot
            .contains_key(&EncounterId::Added(ContentId::new("near_trail_worm")))
    );

    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
    let fresh_population = find_encounter(
        &mut fresh,
        EncounterId::Added(ContentId::new("far_trail_worm")),
    );
    let population_health = fresh
        .get::<Health>(fresh_population)
        .expect("fresh population health")
        .maximum();
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore due-area save");

    let fresh_individual = find_encounter(
        &mut fresh,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let health = fresh
        .get::<Health>(fresh_individual)
        .expect("restored individual health");
    assert_eq!(health.current(), health.maximum());
    assert_eq!(
        fresh
            .get::<Transform>(fresh_individual)
            .expect("restored individual pose")
            .translation,
        pose
    );
    assert!(
        fresh
            .get::<ExperienceReward>(fresh_individual)
            .expect("restored individual reward")
            .player_contributed
    );
    assert!(fresh.get::<Dead>(fresh_population).is_none());
    assert_eq!(
        fresh
            .get::<Health>(fresh_population)
            .expect("renewed population health")
            .current(),
        population_health
    );
}

#[test]
fn consequential_placement_corpse_and_loot_survive_due_renewal_until_looted() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
    let individual = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    let loot = vec![
        Pickup {
            item: ItemKind::WormMeat,
            quantity: 2,
        },
        Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        },
    ];
    world
        .get_mut::<Health>(individual)
        .expect("individual health")
        .set_current(1.0);
    world.entity_mut(individual).insert((
        Dead,
        CorpseLoot {
            stacks: loot.clone(),
            area: Area::Surface,
        },
    ));
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.surface_last_kill = Some(0);
    }

    interact_with(&mut world, bed);
    // Death is determined by the marker, and sleep leaves the corpse's health alone.
    assert_eq!(
        world
            .get::<Health>(individual)
            .expect("corpse health")
            .current(),
        1.0
    );
    let snapshot = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("dead individual save")
        .clone();
    let id = EncounterId::Added(ContentId::new("near_trail_worm"));
    assert!(snapshot.encounters[&id].actor.dead);
    assert_eq!(snapshot.corpse_loot[&id], loot);

    let fresh_dir = TestDirectory::new();
    let (mut fresh, fresh_bed, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
    fresh.insert_resource(RunSave(Some(Arc::new(snapshot))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore dead individual");
    let restored = find_encounter(&mut fresh, id);
    assert!(fresh.get::<Dead>(restored).is_some());
    assert_eq!(
        fresh
            .get::<CorpseLoot>(restored)
            .expect("restored corpse")
            .stacks,
        loot
    );
    assert!(fresh.get::<Visibility>(restored).is_none());

    fresh
        .get_mut::<CorpseLoot>(restored)
        .expect("looted corpse")
        .stacks
        .clear();
    interact_with(&mut fresh, fresh_bed);
    let looted = fresh
        .resource::<RunSave>()
        .checkpoint()
        .expect("looted save")
        .clone();
    assert!(!looted.corpse_loot.contains_key(&id));

    let reloaded_dir = TestDirectory::new();
    let (mut reloaded, _, _, _) = bed_world_with_placements(reloaded_dir.path(), placements);
    reloaded.insert_resource(RunSave(Some(Arc::new(looted))));
    reloaded
        .run_system_once(restore_actors)
        .expect("restore looted individual");
    let hidden = find_encounter(&mut reloaded, id);
    assert!(reloaded.get::<Dead>(hidden).is_some());
    assert!(
        reloaded
            .get::<CorpseLoot>(hidden)
            .expect("hidden corpse")
            .is_empty()
    );
    assert_eq!(
        reloaded.get::<Visibility>(hidden),
        Some(&Visibility::Hidden)
    );
}

#[test]
fn guard_checkpoint_restores_hostility_full_health_and_the_unlooted_corpse() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let west = guard_entity(&mut world, GuardPost::West);
    let east = guard_entity(&mut world, GuardPost::East);
    world.resource_mut::<OutpostSecurity>().hostile = true;
    let fight_site = Vec3::new(3.0, 0.0, 1.0);
    let defeated_pose =
        Transform::from_translation(fight_site).with_rotation(Quat::from_rotation_y(1.0));
    world
        .get_mut::<Transform>(west)
        .expect("west pose")
        .translation = fight_site;
    *world.get_mut::<Transform>(east).expect("east pose") = defeated_pose;
    world
        .get_mut::<Health>(west)
        .expect("west health")
        .set_current(90.0);
    world
        .get_mut::<Health>(east)
        .expect("east health")
        .set_current(0.0);
    let (_, _, equipment) = crate::content::test_npcs().loadout(NpcId::Orren, test_items());
    let weapon = equipment
        .get(EquipmentSlot::MainHand)
        .expect("guard weapon");
    let loot = Pickup {
        item: weapon,
        quantity: 1,
    };
    world
        .entity_mut(east)
        .insert((Dead, CorpseLoot::new(weapon, Area::Surface)));
    world
        .get_mut::<ExperienceReward>(west)
        .expect("west XP")
        .player_contributed = true;
    interact_with(&mut world, bed);
    assert_eq!(
        world.get::<CorpseLoot>(east).expect("east loot").stacks,
        [loot]
    );

    let path = dir.path();
    let saved = read_save(&path).expect("guard checkpoint");
    let placements = crate::content::test_relocated_guard_post();
    let (mut rebuilt, _, _, _) = bed_world_with_placements(path, &placements);
    let west = guard_entity(&mut rebuilt, GuardPost::West);
    let east = guard_entity(&mut rebuilt, GuardPost::East);
    rebuilt.insert_resource(RunSave(Some(Arc::new(saved))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore guards");
    assert!(rebuilt.resource::<OutpostSecurity>().hostile);
    let health = rebuilt.get::<Health>(west).expect("west health");
    assert_eq!(health.current(), health.maximum());
    assert_eq!(
        *rebuilt.get::<Transform>(west).expect("west pose"),
        placements.guard_post(GuardPost::West).home()
    );
    assert!(
        rebuilt
            .get::<ExperienceReward>(west)
            .expect("west XP")
            .player_contributed
    );
    assert_eq!(
        *rebuilt.get::<Transform>(east).expect("east pose"),
        defeated_pose
    );
    assert!(rebuilt.get::<Dead>(east).is_some());
    assert!(rebuilt.get::<Collider>(east).is_none());
    assert_eq!(
        rebuilt.get::<CorpseLoot>(east).expect("east loot").stacks,
        [loot]
    );
    assert_ne!(rebuilt.get::<Visibility>(east), Some(&Visibility::Hidden));
}

#[test]
fn hostile_checkpoint_saves_the_failed_footing_drill_beside_living_orren() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let mut journal = test_journal();
    journal.record(QuestAction::AcceptedFindYourFooting);
    journal.record(QuestAction::RanToBeacon);
    let _ = journal.take_completion_xp();
    // The alarm reaction has already failed the drill in the live
    // journal, as its ordering before bed capture guarantees.
    journal.sync_guard_hostility(true);
    world.insert_resource(journal);
    world.resource_mut::<OutpostSecurity>().hostile = true;
    interact_with(&mut world, bed);

    let saved = read_save(&dir.path()).expect("hostile footing checkpoint");
    assert!(saved.guards_hostile());
    assert_eq!(
        saved.dead_guard_npcs(test_placements()),
        Vec::<NpcId>::new(),
        "Orren stands alive in the hostile checkpoint"
    );

    let mut restored = restore_test_journal(&saved.journal);
    restored.sync_dead_npcs(saved.dead_guard_npcs(test_placements()));
    restored.sync_guard_hostility(saved.guards_hostile());
    assert_eq!(
        restored.status(FIND_YOUR_FOOTING),
        Some(QuestStatus::Failed)
    );
    assert!(
        matches!(
            &restored
                .entries()
                .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
                .expect("failed drill")
                .1
                .outcome,
            QuestOutcome::Failed(reason) if reason.as_str() == FIND_YOUR_FOOTING_HOSTILE_REASON
        ),
        "the saved failure stays failed on every later load"
    );
    assert!(!restored.is_tracked(FIND_YOUR_FOOTING));
    assert!(!restored.can_start(FIND_YOUR_FOOTING, QuestAction::AcceptedFindYourFooting));
    restored.record(QuestAction::ReportedFindYourFooting);
    assert_eq!(restored.take_completion_xp(), 0);
}

#[test]
fn friendly_checkpoint_restores_the_active_footing_drill_and_its_tracked_steps() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let mut journal = test_journal();
    journal.record(QuestAction::AcceptedFindYourFooting);
    journal.record(QuestAction::RanToBeacon);
    journal.record(QuestAction::SprintedToDummy);
    let _ = journal.take_completion_xp();
    world.insert_resource(journal);
    interact_with(&mut world, bed);

    let saved = read_save(&dir.path()).expect("friendly footing checkpoint");
    assert!(!saved.guards_hostile());
    assert_eq!(
        saved.dead_guard_npcs(test_placements()),
        Vec::<NpcId>::new()
    );
    assert!(
        saved
            .journal
            .tracked
            .iter()
            .any(|id| id == FIND_YOUR_FOOTING),
        "tracking is captured beside the credited steps"
    );

    let mut restored = restore_test_journal(&saved.journal);
    restored.sync_dead_npcs(saved.dead_guard_npcs(test_placements()));
    restored.sync_guard_hostility(saved.guards_hostile());
    assert_eq!(
        restored.status(FIND_YOUR_FOOTING),
        Some(QuestStatus::Active)
    );
    assert!(restored.expects(QuestAction::DodgedBesideDummy));
    assert!(restored.is_tracked(FIND_YOUR_FOOTING));
    assert_eq!(restored.take_completion_xp(), 0);
    for action in [
        QuestAction::DodgedBesideDummy,
        QuestAction::ReachedTrainingGround,
        QuestAction::JumpedNarrowFissure,
        QuestAction::SprintJumpedWideFissure,
    ] {
        restored.record(action);
        assert_eq!(restored.take_completion_xp(), 0);
    }
    restored.record(QuestAction::ReportedFindYourFooting);
    assert!(restored.is_complete(FIND_YOUR_FOOTING));
    let reward = restored
        .completion_reward(FIND_YOUR_FOOTING)
        .expect("footing reward");
    assert_eq!(restored.take_completion_xp(), reward);
    restored.record(QuestAction::ReportedFindYourFooting);
    assert_eq!(restored.take_completion_xp(), 0);
}

#[test]
fn dead_orren_guard_checkpoint_hides_the_footing_drill_on_restore() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let east = guard_entity(&mut world, GuardPost::East);
    world
        .get_mut::<Health>(east)
        .expect("east health")
        .set_current(0.0);
    world.entity_mut(east).insert(Dead);
    let mut journal = test_journal();
    assert!(!journal.record_npc_death(NpcId::Orren));
    world.insert_resource(journal);
    interact_with(&mut world, bed);

    let saved_path = dir.path();
    let saved = read_save(&saved_path).expect("dead Orren checkpoint");
    assert!(
        !saved.guards_hostile(),
        "Orren's death is not the hostility alarm"
    );
    assert_eq!(
        saved.dead_guard_npcs(test_placements()),
        [NpcId::Orren],
        "the defeated guard encounter maps back to Orren"
    );

    let (mut rebuilt, _, _, _) = bed_world(path.clone());
    let east = guard_entity(&mut rebuilt, GuardPost::East);
    rebuilt.insert_resource(RunSave(Some(Arc::new(
        read_save(&saved_path).expect("reload"),
    ))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore guards");
    assert!(rebuilt.get::<Dead>(east).is_some());
    assert!(rebuilt.get::<Collider>(east).is_none());

    let mut restored = restore_test_journal(&saved.journal);
    restored.sync_dead_npcs(saved.dead_guard_npcs(test_placements()));
    restored.sync_guard_hostility(saved.guards_hostile());
    assert_eq!(restored.status(FIND_YOUR_FOOTING), None);
    assert!(!restored.can_start(FIND_YOUR_FOOTING, QuestAction::AcceptedFindYourFooting));
    restored.record(QuestAction::AcceptedFindYourFooting);
    assert_eq!(restored.status(FIND_YOUR_FOOTING), None);
    assert_eq!(
        restored.status(LAST_LIGHT),
        Some(QuestStatus::Active),
        "the main quest is not gated by Orren's death"
    );
    assert_eq!(restored.take_completion_xp(), 0);
}

fn guard_entity(world: &mut World, post: GuardPost) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == EncounterId::Guard(post)).then_some(entity))
        .expect("guard fixture")
}

#[test]
fn the_cavern_quest_restores_its_current_step_and_completion_without_repeating_xp() {
    let dir = TestDirectory::new();
    let path = dir.path();
    let (mut world, bed, _, _) = bed_world(path.clone());
    let mut journal = test_relay_journal();
    journal.offer_cavern_report();
    journal.record(QuestAction::ReportedArchiveHushcap);
    for id in [
        crate::content::ContentId::new("cave_first_west_hushcap"),
        crate::content::ContentId::new("cave_first_east_hushcap"),
        crate::content::ContentId::new("cave_split_west_hushcap"),
        crate::content::ContentId::new("cave_split_east_hushcap"),
    ] {
        journal.credit_cavern_defeat(id);
    }
    world.insert_resource(journal);
    interact_with(&mut world, bed);

    let checkpoint = read_save(&dir.path()).expect("read the cave quest checkpoint");
    let inspection =
        crate::save_inspector::inspect(Some(&dir.path())).expect("inspect cavern credits");
    let first_id =
        EncounterId::Added(crate::content::ContentId::new("cave_first_west_hushcap")).key();
    assert!(
        inspection["cavern_defeats"]
            .as_array()
            .expect("credited IDs")
            .iter()
            .any(|id| id == first_id.as_str())
    );
    let mut restored = restore_test_journal(&checkpoint.journal);
    assert_eq!(restored.cavern_defeat_count(), 4);
    restored.credit_cavern_defeat(crate::content::ContentId::new("cave_first_west_hushcap"));
    assert!(!restored.has_occurred(QuestAction::DefeatedFiveCavernHushcaps));
    restored.credit_cavern_defeat(crate::content::ContentId::new("cave_split_far_hushcap"));
    assert_eq!(restored.cavern_defeat_count(), 5);
    // The fifth defeat restores onto the return objective with XP unpaid.
    assert!(!restored.is_complete(CONTAIN_THE_HUSHCAPS));
    assert!(restored.expects(QuestAction::ReportedCavernHushcaps));
    assert_eq!(restored.take_completion_xp(), 0);
    restored.record(QuestAction::ReportedCavernHushcaps);
    restored.record(QuestAction::AcceptedGreetCaravan);
    assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
    let contain_reward = restored
        .completion_reward(CONTAIN_THE_HUSHCAPS)
        .expect("contain reward");
    assert_eq!(restored.take_completion_xp(), contain_reward);
    assert_eq!(
        restored.status(crate::quest::GREET_THE_CARAVAN),
        Some(QuestStatus::Active)
    );
    restored.record(QuestAction::CaravanArrived);
    assert!(!restored.expects(QuestAction::ShowedTovanMycelium));
    restored.record(QuestAction::AcceptedTovanMycelium);
    assert!(restored.expects(QuestAction::ShowedTovanMycelium));
    restored.record(QuestAction::ShowedTovanMycelium);
    assert!(restored.is_complete(crate::quest::TOVANS_MYCELIUM));
    assert_eq!(restored.take_completion_xp(), 60);
    world.insert_resource(restored);
    interact_with(&mut world, bed);

    let checkpoint = read_save(&dir.path()).expect("read the completed cave quest checkpoint");
    let mut restored = restore_test_journal(&checkpoint.journal);
    assert!(restored.is_complete(CONTAIN_THE_HUSHCAPS));
    assert!(restored.is_complete(crate::quest::TOVANS_MYCELIUM));
    assert_eq!(
        restored.status(crate::quest::GREET_THE_CARAVAN),
        Some(QuestStatus::Active)
    );
    assert!(restored.has_occurred(QuestAction::CaravanArrived));
    assert_eq!(restored.cavern_defeat_count(), 5);
    assert_eq!(restored.take_completion_xp(), 0);
}

fn encounter_entity(world: &mut World, id: ContentId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, found)| (*found == EncounterId::Added(id)).then_some(entity))
        .expect("the cave encounter is in the checkpoint fixture")
}

#[test]
fn bed_checkpoint_restores_healed_defeated_and_looted_cave_encounters() {
    let path = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(path.path());
    let damaged = encountered_cave_actors(&mut world);
    let [hushcap, worm, roach] = damaged;
    let moved = world
        .get::<Transform>(hushcap)
        .expect("Hushcap pose")
        .translation
        + Vec3::X;
    world
        .get_mut::<Transform>(hushcap)
        .expect("Hushcap pose")
        .translation = moved;
    world
        .get_mut::<Health>(hushcap)
        .expect("Hushcap health")
        .set_current(23.0);
    world
        .get_mut::<ExperienceReward>(hushcap)
        .expect("Hushcap award")
        .player_contributed = true;
    for defeated in [worm, roach] {
        world
            .get_mut::<Health>(defeated)
            .expect("encounter health")
            .set_current(0.0);
        world.entity_mut(defeated).insert(Dead);
    }
    world
        .get_mut::<CorpseLoot>(roach)
        .expect("roach corpse loot")
        .stacks
        .clear();
    interact_with(&mut world, bed);

    let (mut rebuilt, _, _, _) = bed_world(path.path());
    let [hushcap, worm, roach] = encountered_cave_actors(&mut rebuilt);
    rebuilt.insert_resource(RunSave(Some(Arc::new(
        read_save(&path.path()).expect("load the v6 cave checkpoint"),
    ))));
    rebuilt
        .run_system_once(restore_actors)
        .expect("restore cave encounters");
    assert_eq!(
        rebuilt
            .get::<Transform>(hushcap)
            .expect("restored Hushcap")
            .translation,
        moved
    );
    let health = rebuilt.get::<Health>(hushcap).expect("restored health");
    assert_eq!(health.current(), health.maximum());
    assert!(
        !rebuilt
            .get::<ExperienceReward>(hushcap)
            .expect("restored reward")
            .player_contributed
    );
    for defeated in [worm, roach] {
        assert!(rebuilt.get::<Dead>(defeated).is_some());
        assert!(rebuilt.get::<Collider>(defeated).is_none());
    }
    // The worm's unlooted stacks are lost at sleep: disposable
    // corpse loot never enters the save format.
    assert!(
        rebuilt
            .get::<CorpseLoot>(worm)
            .expect("worm corpse")
            .is_empty()
    );
    assert!(
        rebuilt
            .get::<CorpseLoot>(roach)
            .expect("roach corpse")
            .is_empty()
    );
    assert_eq!(rebuilt.get::<Visibility>(worm), Some(&Visibility::Hidden));
    assert_eq!(rebuilt.get::<Visibility>(roach), Some(&Visibility::Hidden));
}

fn encountered_cave_actors(world: &mut World) -> [Entity; 3] {
    [
        crate::content::ContentId::new("cave_first_west_hushcap"),
        crate::content::ContentId::new("cave_split_worm"),
        crate::content::ContentId::new("cave_gallery_roach"),
    ]
    .map(|id| encounter_entity(world, id))
}

#[test]
fn pause_picker_loads_the_selected_save_into_the_loading_state() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 3, test_items())
    );
    interact_with(&mut world, bed);

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
        .insert_state(GameState::Paused)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::controls::Keybinds>()
        .init_resource::<SettingsMenu>()
        .init_resource::<RunSave>()
        .insert_resource(test_items().clone())
        .insert_resource(crate::content::test_placements().clone())
        .insert_resource(crate::content::test_powers().clone())
        .insert_resource(crate::content::test_recipes().clone())
        .insert_resource(SaveSlot::open(Some(dir.0.clone())))
        .add_plugins(TitlePlugin);
    app.update();

    app.world_mut()
        .resource_mut::<crate::ui::title::picker::SavePicker>()
        .open();
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    app.update();

    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Loading
    );
    let save = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("pause picker loaded the selected checkpoint");
    assert_eq!(save.inventory.count(ItemKind::Battery), 3);
}

#[test]
fn title_mouse_and_keyboard_load_a_saved_run_and_start_leaves_the_slot_intact() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 3, test_items())
    );
    interact_with(&mut world, bed);

    let mut app_to_start = None;
    for control in [Some(KeyCode::KeyS), Some(KeyCode::Tab), None] {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::controls::Keybinds>()
            .init_resource::<SettingsMenu>()
            .init_resource::<RunSave>()
            .insert_resource(test_items().clone())
            .insert_resource(crate::content::test_placements().clone())
            .insert_resource(crate::content::test_powers().clone())
            .insert_resource(crate::content::test_recipes().clone())
            .insert_resource(crate::content::test_backgrounds().clone())
            .insert_resource(SaveSlot::open(Some(dir.0.clone())))
            .add_plugins(TitlePlugin);
        app.update();

        let world = app.world_mut();
        if let Some(key) = control {
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.press(key);
            keys.press(KeyCode::Enter);
        } else {
            let mut query = world.query::<(&Text, &ChildOf)>();
            let load = query
                .iter(world)
                .find_map(|(text, parent)| {
                    (text.as_str() == "Load Game").then_some(parent.parent())
                })
                .expect("load button exists");
            let window = world.spawn_empty().id();
            let camera = world.spawn_empty().id();
            world.trigger(crate::interaction::pointer_click(load, window, camera));
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Loading
        );
        let save = app
            .world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("loaded checkpoint");
        assert_eq!(save.inventory.count(ItemKind::Battery), 3);

        let world = app.world_mut();
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<RunSave>().checkpoint().is_some());
        assert!(app.world().resource::<SaveSlot>().available());
        app_to_start = Some(app);
    }
    submit_name_then_confirm_profession(
        app_to_start
            .as_mut()
            .expect("a title app from the load loop"),
    );
}

#[test]
fn title_and_pause_pickers_load_older_and_newer_files_at_their_own_beds() {
    let dir = TestDirectory::new();
    let (mut world, tent_bed, _, _) = bed_world(dir.path());
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 3, test_items())
    );
    interact_with(&mut world, tent_bed);
    let tent_path = dir.path();
    set_save_modified(&tent_path, 100);

    let inn_bed = world.spawn(CheckpointBed(CROSSING_INN_BED)).id();
    // The inn bed refuses sleep until the stores hand-in completes;
    // stage that completion so this picker test saves at the inn.
    world
        .resource_mut::<QuestJournal>()
        .complete_inn_infestation();
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .remove(ItemKind::Battery, 3)
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Scrap, 2, test_items())
    );
    interact_with(&mut world, inn_bed);
    let inn_path = dir.path();
    set_save_modified(&inn_path, 200);
    assert_ne!(tent_path, inn_path);

    // The pause picker opens on the newest file: the inn checkpoint.
    let newer = picker_loaded_checkpoint(&dir.0, false, false);
    assert_eq!(newer.checkpoint_bed, CROSSING_INN_BED);
    assert_eq!(newer.inventory.count(ItemKind::Battery), 0);
    assert!(newer.inventory.count(ItemKind::Scrap) >= 2);

    // The title picker steps down to the older file: the tent checkpoint.
    let older = picker_loaded_checkpoint(&dir.0, true, true);
    assert_eq!(older.checkpoint_bed, STARTING_TENT_BED);
    assert_eq!(older.inventory.count(ItemKind::Battery), 3);
    assert_eq!(older.inventory.count(ItemKind::Scrap), 0);
}

fn set_save_modified(path: &Path, seconds: u64) {
    File::options()
        .write(true)
        .open(path)
        .expect("open save to set its time")
        .set_times(
            fs::FileTimes::new().set_modified(UNIX_EPOCH + std::time::Duration::from_secs(seconds)),
        )
        .expect("set save modified time");
}

/// Open the save picker on the title or pause screen, optionally step
/// down to the older file, confirm with Menu Action, and return the
/// checkpoint the picker loaded.
fn picker_loaded_checkpoint(dir: &Path, title: bool, older: bool) -> Snapshot {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
        .init_asset::<Image>()
        .insert_state(if title {
            GameState::Title
        } else {
            GameState::Paused
        })
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::controls::Keybinds>()
        .init_resource::<SettingsMenu>()
        .init_resource::<RunSave>()
        .insert_resource(test_items().clone())
        .insert_resource(crate::content::test_placements().clone())
        .insert_resource(crate::content::test_powers().clone())
        .insert_resource(crate::content::test_recipes().clone())
        .insert_resource(SaveSlot::open(Some(dir.to_owned())))
        .add_plugins(TitlePlugin);
    if title {
        app.world_mut()
            .insert_resource(crate::content::test_backgrounds().clone());
    }
    app.update();
    app.world_mut()
        .resource_mut::<crate::ui::title::picker::SavePicker>()
        .open();
    app.update();
    if older {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowDown);
        app.update();
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Loading,
        "the picker must load the selected save"
    );
    app.world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("picker loaded checkpoint")
        .clone()
}

/// Type a name on the title screen, then confirm the profession question.
/// The fresh run starts on confirmation, clearing any loaded checkpoint.
/// Menu Action's Enter secondary is cleared first,
/// as in a stored config from before that default existed,
/// so the name is pinned to plain Enter confirmation,
/// independent of the bindings (E must stay typable);
/// the profession question after it still confirms via Menu Action.
fn submit_name_then_confirm_profession(app: &mut App) {
    app.world_mut()
        .resource_mut::<crate::controls::Keybinds>()
        .clear_slot(
            crate::controls::Control::MenuAction,
            crate::controls::KeybindSlot::Secondary,
        );
    let window = app.world_mut().spawn_empty().id();
    let over_limit = "a".repeat(crate::player::MAX_PLAYER_NAME_CHARS + 1);
    for (key_code, logical_key, text) in [
        (KeyCode::Enter, bevy::input::keyboard::Key::Enter, None),
        (
            KeyCode::KeyI,
            bevy::input::keyboard::Key::Character("invalid!".into()),
            Some("invalid!".into()),
        ),
        (
            KeyCode::KeyA,
            bevy::input::keyboard::Key::Character(over_limit.clone().into()),
            Some(over_limit.into()),
        ),
        (KeyCode::Enter, bevy::input::keyboard::Key::Enter, None),
    ] {
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                key_code,
                logical_key,
                state: bevy::input::ButtonState::Pressed,
                text,
                repeat: false,
                window,
            });
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
        assert!(
            app.world()
                .resource::<crate::player::NewPlayerName>()
                .0
                .is_empty()
        );
    }
    for (key_code, logical_key, text) in [
        (
            KeyCode::KeyN,
            bevy::input::keyboard::Key::Character("New Name".into()),
            Some("New Name".into()),
        ),
        (KeyCode::Enter, bevy::input::keyboard::Key::Enter, None),
    ] {
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                key_code,
                logical_key,
                state: bevy::input::ButtonState::Pressed,
                text,
                repeat: false,
                window,
            });
        app.update();
    }
    assert!(
        app.world()
            .resource::<crate::ui::title::profession::ProfessionPicker>()
            .is_open()
    );
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Loading
    );
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        app.world().resource::<crate::player::NewPlayerName>().0,
        "New Name"
    );
    assert!(
        app.world()
            .resource::<crate::player::NewBackground>()
            .0
            .is_some()
    );
}

#[test]
fn bed_save_preserves_scrip_and_merchant_state_and_restocks_after_six_sleeps() {
    use crate::{attributes::PriceMultiplier, trading::buy_price};

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let items = test_items();
    let merchant_id = ContentId::new("tovan");
    let initial_stock = BTreeMap::from([
        (ItemKind::MethanePouch, 4),
        (ItemKind::Scrap, 6),
        (ItemKind::MethaneIce, 5),
    ]);
    let initial_purse = 250;
    let merchant_entity = world
        .spawn(Merchant::new(merchant_id, initial_stock, initial_purse))
        .id();
    world.entity_mut(player).insert(Scrip(500));

    let charm = *world
        .get::<PriceMultiplier>(player)
        .expect("player charm multiplier");
    let pouch_cost = buy_price(
        items[ItemKind::MethanePouch]
            .base_value()
            .expect("methane pouch is tradable"),
        charm,
    );
    {
        let mut bag = Inventory::default();
        let mut scrip = *world.get::<Scrip>(player).expect("player scrip");
        let mut merchant = world
            .get_mut::<Merchant>(merchant_entity)
            .expect("spawned merchant");
        merchant
            .buy(
                ItemKind::MethanePouch,
                2,
                items,
                charm,
                0,
                &mut bag,
                &mut scrip,
            )
            .expect("valid buy depletes merchant stock");
        world.entity_mut(player).insert((bag, scrip));
    }

    // Days 1..=5 preserve the modified merchant state and player scrip without restocking.
    for day in 1..=5 {
        interact_with(&mut world, bed);
        let saved = read_save(&dir.path()).expect("read save");
        assert_eq!(saved.player_scrip(), Scrip(500 - pouch_cost * 2));
        let saved_merchant = saved
            .merchant(merchant_id)
            .expect("merchant saved in snapshot");
        assert_eq!(saved_merchant.stock.get(&ItemKind::MethanePouch), Some(&2));
        assert_eq!(saved_merchant.purse, initial_purse + pouch_cost * 2);
        assert_eq!(saved_merchant.restock_started_day, Some(0));
        assert_eq!(saved.world.day, day);

        let live_merchant = world
            .get::<Merchant>(merchant_entity)
            .expect("live merchant");
        assert_eq!(live_merchant.stock_of(ItemKind::MethanePouch), 2);
        assert_eq!(live_merchant.purse(), initial_purse + pouch_cost * 2);
        assert_eq!(live_merchant.restock_started_day(), Some(0));
    }

    // Restore into a fresh merchant with baseline values to verify restore_actors reloads saved state.
    let mut reloaded = read_save(&dir.path()).expect("reload day-5 save");
    reloaded
        .apply_catalogs(
            items,
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect("validate merchant save");
    world.insert_resource(RunSave(Some(Arc::new(reloaded))));
    {
        let mut merchant = world
            .get_mut::<Merchant>(merchant_entity)
            .expect("live merchant");
        *merchant = Merchant::new(
            merchant_id,
            BTreeMap::from([
                (ItemKind::MethanePouch, 4),
                (ItemKind::Scrap, 6),
                (ItemKind::MethaneIce, 5),
            ]),
            initial_purse,
        );
    }
    world
        .run_system_once(restore_actors)
        .expect("restore actors");
    let restored_merchant = world
        .get::<Merchant>(merchant_entity)
        .expect("restored merchant");
    assert_eq!(restored_merchant.stock_of(ItemKind::MethanePouch), 2);
    assert_eq!(restored_merchant.purse(), initial_purse + pouch_cost * 2);
    assert_eq!(restored_merchant.restock_started_day(), Some(0));

    // Sleep 6th day without saving first to verify sleep_without_saving also restocks.
    world.write_message(SleepWithoutSaving(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving");
    let live_merchant = world
        .get::<Merchant>(merchant_entity)
        .expect("restocked merchant");
    assert_eq!(live_merchant.stock_of(ItemKind::MethanePouch), 4);
    assert_eq!(live_merchant.purse(), initial_purse);
    assert_eq!(live_merchant.restock_started_day(), None);
    // Checkpoint remains on day 5 with the pre-restock state.
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("checkpoint preserved")
        .clone();
    assert_eq!(checkpoint.world.day, 5);
    assert_eq!(
        checkpoint
            .merchant(merchant_id)
            .expect("checkpoint merchant")
            .stock
            .get(&ItemKind::MethanePouch),
        Some(&2)
    );

    // Save at bed on day 6 from the day-5 checkpoint to verify saved restock persistence.
    world.resource_mut::<RespawnClock>().day = 5;
    world
        .run_system_once(restore_actors)
        .expect("restore day-5 merchant");
    interact_with(&mut world, bed);
    let day_6 = read_save(&dir.path()).expect("read day-6 save");
    let restocked = day_6.merchant(merchant_id).expect("day-6 merchant");
    assert_eq!(restocked.stock.get(&ItemKind::MethanePouch), Some(&4));
    assert_eq!(restocked.purse, initial_purse);
    assert_eq!(restocked.restock_started_day, None);
}

#[test]
fn merchant_save_rejects_future_restock_day_and_non_tradable_stock() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let merchant_id = ContentId::new("tovan");
    world.spawn(Merchant::new(
        merchant_id,
        BTreeMap::from([(ItemKind::Scrap, 3)]),
        100,
    ));
    interact_with(&mut world, bed);
    let file = dir.path();
    let mut snapshot = read_save(&file).expect("valid checkpoint");

    let mut future_restock = snapshot.clone();
    future_restock
        .merchants
        .get_mut(&merchant_id)
        .expect("saved merchant")
        .restock_started_day = Some(snapshot.world.day + 1);
    assert!(!future_restock.is_valid());

    snapshot
        .merchants
        .get_mut(&merchant_id)
        .expect("saved merchant")
        .stock
        .insert(ItemKind::Battery, 1);
    let error = snapshot
        .apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
        )
        .expect_err("non-tradable stock must be rejected");
    assert!(error.contains("non-tradable"), "{error}");
}

#[test]
fn tovan_shop_unlock_survives_bed_save_and_restore() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    assert!(!world.resource::<ShopUnlocks>().tovan);

    world.resource_mut::<ShopUnlocks>().tovan = true;
    interact_with(&mut world, bed);

    let saved = read_save(&dir.path()).expect("read shop unlock checkpoint");
    assert!(saved.world.tovan_shop_unlocked);

    world.resource_mut::<ShopUnlocks>().tovan = false;
    world.insert_resource(RunSave(Some(Arc::new(saved))));
    world
        .run_system_once(restore_actors)
        .expect("restore shop unlock flag");
    assert!(world.resource::<ShopUnlocks>().tovan);
}

fn worm_nest_renewal_placements() -> Placements {
    ron::from_str(
        r#"(
            starter_stock: [
                (chest: Lamp, stacks: []),
                (chest: Supply, stacks: []),
                (chest: Gear, stacks: []),
            ],
            pickups: [],
            encounters: [
                (id: "near_trail_worm", enemy: "relay_roach", area: Surface, position: (14.0, 2.0, -27.0), yaw_degrees: 0.0),
                (id: "relay_roach", enemy: "relay_roach", area: OldRelay, position: (7.0, -8.8, -20.5), yaw_degrees: 0.0),
                (id: "nest_disposable", enemy: "relay_roach", area: WormNest, position: (-98.0, -12.0, -86.0), yaw_degrees: 0.0),
                (id: "nest_consequential", enemy: "relay_roach", area: WormNest, position: (-114.0, -12.0, -126.5), yaw_degrees: 0.0, consequential: true),
            ],
            guard_posts: [
                (id: "guard_west", npc: "sella", position: (-4.22, 0.0, -8.77), facing_xz: (1.0, 0.30), interaction_height_m: 0.35, consequential: true),
                (id: "guard_east", npc: "orren", position: (-4.22, 0.0, -11.23), facing_xz: (1.0, 0.30), interaction_height_m: 0.35, consequential: true),
            ],
        )"#,
    )
    .expect("worm nest renewal test placements parse")
}

fn init_session_reset_resources(world: &mut World) {
    world.init_resource::<Messages<Hit>>();
    world.init_resource::<Messages<ConfirmedHit>>();
    world.init_resource::<Messages<ActorDefeated>>();
    world.insert_resource(crate::content::test_enemies().clone());
    world.insert_resource(crate::loading::EnemyVisuals::test_stub(
        &crate::roach::MODEL,
    ));
}

fn kill_encounter(world: &mut World, id: EncounterId, area: Area, loot: Vec<Pickup>) {
    let entity = find_encounter(world, id);
    world
        .get_mut::<Health>(entity)
        .expect("encounter health")
        .set_current(0.0);
    world
        .entity_mut(entity)
        .insert((Dead, CorpseLoot { stacks: loot, area }));
    world.resource_mut::<Messages<ActorDefeated>>().clear();
    world.write_message(ActorDefeated(entity));
    world
        .run_system_once(record_disposable_deaths)
        .expect("record disposable death");
}

fn reload_with_placements(dir: &TestDirectory, placements: &Placements, save: Snapshot) -> World {
    let (mut fresh, _, _, _) = bed_world_with_placements(dir.path(), placements);
    init_session_reset_resources(&mut fresh);
    let prior_encounters: Vec<Entity> = fresh
        .query_filtered::<Entity, With<EncounterId>>()
        .iter(&fresh)
        .collect();
    for entity in prior_encounters {
        fresh.entity_mut(entity).insert(crate::world::SessionEntity);
    }
    fresh.insert_resource(RunSave(Some(Arc::new(save))));
    reset_session(&mut fresh);
    assert_eq!(
        fresh.query::<&EncounterId>().iter(&fresh).count(),
        0,
        "reset_session must clear prior session encounters before spawning fresh actors"
    );
    let enemies = crate::content::test_enemies();
    for entry in placements.encounters() {
        let definition = enemies.get(entry.enemy).expect("fixture enemy exists");
        let item = definition
            .body()
            .loot
            .first()
            .map_or(ItemKind::Scrap, |loot| loot.item);
        fresh.spawn((
            crate::world::SessionEntity,
            EncounterId::Added(entry.id),
            entry.class(),
            Transform::from_translation(entry.position.into()),
            Health::new(f64::from(definition.body().health)),
            CorpseLoot::new(item, entry.area),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ));
    }
    for entry in placements.guard_posts() {
        fresh.spawn((
            crate::world::SessionEntity,
            EncounterId::Guard(entry.post()),
            entry.class(),
            entry.home(),
            Health::new(140.0),
            CorpseLoot::new(ItemKind::Scrap, Area::Surface),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ));
    }
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors after reset_session");
    // This fixture constructs all its actors in one pass; initialize the
    // interior actors as the in-game builder would on first entry.
    for area in [Area::OldRelay, Area::WormNest] {
        restore_area_records(&mut fresh, area, LiveRestoreMode::Reentry);
    }
    fresh
}

#[test]
fn worm_nest_kill_tracking_ignores_consequential_and_stays_isolated() {
    let dir = TestDirectory::new();
    let placements = worm_nest_renewal_placements();
    let (mut world, _, _, _) = bed_world_with_placements(dir.path(), &placements);
    init_session_reset_resources(&mut world);
    world.resource_mut::<RespawnClock>().day = 3;

    kill_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("nest_consequential")),
        Area::WormNest,
        vec![],
    );
    assert_eq!(
        world.resource::<RespawnClock>().last_kill(Area::WormNest),
        None
    );

    kill_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("nest_disposable")),
        Area::WormNest,
        vec![],
    );
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.last_kill(Area::WormNest), Some(3));
    assert_eq!(clock.last_kill(Area::Surface), None);
    assert_eq!(clock.last_kill(Area::OldRelay), None);
}

#[test]
fn worm_nest_below_threshold_preserves_defeated_encounters_across_sleep_and_load() {
    let dir = TestDirectory::new();
    let placements = worm_nest_renewal_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), &placements);
    init_session_reset_resources(&mut world);

    let nest_disposable = EncounterId::Added(ContentId::new("nest_disposable"));
    kill_encounter(&mut world, nest_disposable, Area::WormNest, vec![]);

    for _ in 0..(RESPAWN_DAYS - 2) {
        world.write_message(SleepWithoutSaving(bed));
        world
            .run_system_once(sleep_without_saving)
            .expect("sleep without saving below threshold");
    }
    interact_with(&mut world, bed);

    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day(), RESPAWN_DAYS - 1);
    assert_eq!(clock.last_kill(Area::WormNest), Some(0));

    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let mut run = RunSave::default();
    assert!(slot.load_into(
        0,
        &mut run,
        test_items(),
        &placements,
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    let snapshot = run.checkpoint().expect("loaded checkpoint").clone();
    assert_eq!(snapshot.world.worm_nest_last_kill, Some(0));
    assert!(snapshot.encounters[&nest_disposable].actor.dead);

    let mut reloaded = reload_with_placements(&TestDirectory::new(), &placements, snapshot);
    assert_eq!(
        reloaded
            .resource::<RespawnClock>()
            .last_kill(Area::WormNest),
        Some(0)
    );
    let reloaded_nest = find_encounter(&mut reloaded, nest_disposable);
    assert!(reloaded.get::<Dead>(reloaded_nest).is_some());
}

#[test]
fn worm_nest_renewal_threshold_for_sleep_save_title_load_and_death_rollback() {
    let dir = TestDirectory::new();
    let placements = worm_nest_renewal_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), &placements);
    init_session_reset_resources(&mut world);

    let nest_disposable = EncounterId::Added(ContentId::new("nest_disposable"));
    let nest_consequential = EncounterId::Added(ContentId::new("nest_consequential"));
    let surface_worm = EncounterId::Added(ContentId::new("near_trail_worm"));
    let relay_roach = EncounterId::Added(ContentId::new("relay_roach"));

    kill_encounter(&mut world, nest_disposable, Area::WormNest, vec![]);
    kill_encounter(
        &mut world,
        nest_consequential,
        Area::WormNest,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 1,
        }],
    );
    world.resource_mut::<RespawnClock>().day = 3;
    kill_encounter(&mut world, surface_worm, Area::Surface, vec![]);
    world.resource_mut::<RespawnClock>().day = 4;
    kill_encounter(&mut world, relay_roach, Area::OldRelay, vec![]);

    interact_with(&mut world, bed);
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("pre-threshold checkpoint")
        .clone();
    assert_eq!(checkpoint.world.day, 5);
    assert_eq!(checkpoint.world.worm_nest_last_kill, Some(0));
    assert_eq!(checkpoint.world.surface_last_kill, Some(3));
    assert_eq!(checkpoint.world.relay_last_kill, Some(4));

    let mut renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();
    world.write_message(SleepWithoutSaving(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving reaches threshold");
    let emitted: Vec<_> = renewals
        .read(world.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(emitted, [Area::WormNest]);
    world
        .run_system_once(crate::content::renew_encounters)
        .expect("renew Worm Nest disposables on sleep");

    let live_clock = world.resource::<RespawnClock>();
    assert_eq!(live_clock.day(), RESPAWN_DAYS);
    assert_eq!(live_clock.last_kill(Area::WormNest), None);
    assert_eq!(live_clock.last_kill(Area::Surface), Some(3));
    assert_eq!(live_clock.last_kill(Area::OldRelay), Some(4));
    let renewed_nest = find_encounter(&mut world, nest_disposable);
    let consequential_entity = find_encounter(&mut world, nest_consequential);
    let surface_entity = find_encounter(&mut world, surface_worm);
    let relay_entity = find_encounter(&mut world, relay_roach);
    assert!(world.get::<Dead>(renewed_nest).is_none());
    assert!(world.get::<Dead>(consequential_entity).is_some());
    assert!(world.get::<Dead>(surface_entity).is_some());
    assert!(world.get::<Dead>(relay_entity).is_some());

    // Death rollback restores the pre-sleep checkpoint clock and defeated nest disposable.
    let morning_dir = TestDirectory::new();
    let mut rolled_back = reload_with_placements(&morning_dir, &placements, checkpoint.clone());
    assert_eq!(rolled_back.resource::<RespawnClock>().day(), 5);
    assert_eq!(
        rolled_back
            .resource::<RespawnClock>()
            .last_kill(Area::WormNest),
        Some(0)
    );
    let rolled_nest = find_encounter(&mut rolled_back, nest_disposable);
    assert!(rolled_back.get::<Dead>(rolled_nest).is_some());

    // Bed save at the threshold commits the renewed Worm Nest to the checkpoint and survives title load.
    *rolled_back.resource_mut::<RespawnClock>() = RespawnClock {
        day: RESPAWN_DAYS - 1,
        surface_last_kill: Some(3),
        relay_last_kill: Some(4),
        worm_nest_last_kill: Some(0),
        inn_cellar_last_kill: None,
        auditor_meeting_day: None,
    };
    let mut bed_renewals = rolled_back
        .resource::<Messages<RenewArea>>()
        .get_cursor_current();
    let rolled_bed = rolled_back
        .query_filtered::<Entity, With<CheckpointBed>>()
        .single(&rolled_back)
        .expect("rolled-back bed");
    interact_with(&mut rolled_back, rolled_bed);
    let bed_emitted: Vec<_> = bed_renewals
        .read(rolled_back.resource::<Messages<RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert_eq!(bed_emitted, [Area::WormNest]);

    let mut slot = SaveSlot::open(Some(morning_dir.0.clone()));
    let mut loaded_run = RunSave::default();
    assert!(slot.load_into(
        0,
        &mut loaded_run,
        test_items(),
        &placements,
        crate::content::test_powers(),
        crate::content::test_recipes(),
    ));
    let loaded_snapshot = loaded_run
        .checkpoint()
        .expect("saved morning checkpoint")
        .clone();
    assert_eq!(loaded_snapshot.world.day, RESPAWN_DAYS);
    assert_eq!(loaded_snapshot.world.worm_nest_last_kill, None);
    assert_eq!(loaded_snapshot.world.surface_last_kill, Some(3));
    assert_eq!(loaded_snapshot.world.relay_last_kill, Some(4));
    assert!(!loaded_snapshot.encounters.contains_key(&nest_disposable));
    assert!(loaded_snapshot.encounters[&nest_consequential].actor.dead);

    let mut title_loaded =
        reload_with_placements(&TestDirectory::new(), &placements, loaded_snapshot);
    assert_eq!(
        title_loaded
            .resource::<RespawnClock>()
            .last_kill(Area::WormNest),
        None
    );
    let title_nest = find_encounter(&mut title_loaded, nest_disposable);
    let title_consequential = find_encounter(&mut title_loaded, nest_consequential);
    let title_surface = find_encounter(&mut title_loaded, surface_worm);
    let title_relay = find_encounter(&mut title_loaded, relay_roach);
    assert!(title_loaded.get::<Dead>(title_nest).is_none());
    assert!(title_loaded.get::<Dead>(title_consequential).is_some());
    assert!(title_loaded.get::<Dead>(title_surface).is_some());
    assert!(title_loaded.get::<Dead>(title_relay).is_some());
}

#[test]
fn validation_rejects_future_kill_day_in_any_area() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut snapshot = read_save(&dir.path()).expect("read valid snapshot");
    snapshot.world.worm_nest_last_kill = Some(snapshot.world.day + 1);
    assert!(!snapshot.is_valid());
    snapshot.world.worm_nest_last_kill = None;
    snapshot.world.inn_cellar_last_kill = Some(snapshot.world.day + 1);
    assert!(!snapshot.is_valid());
}

/// Catalogs and stub pickup assets so live restoration can spawn a
/// recorded stack the fresh build missed, with its scene attached.
fn insert_pickup_stubs(world: &mut World) {
    let items = test_items().clone();
    world.insert_resource(items.clone());
    let mut gltfs = Assets::<bevy::gltf::Gltf>::default();
    let pickup_handle = gltfs.add(crate::loading::test_gltf());
    world.insert_resource(gltfs);
    world.insert_resource(crate::loading::GameAssets::test_stub(&items, pickup_handle));
}

fn live_world() -> World {
    let mut world = World::new();
    world.insert_resource(crate::content::test_placements().clone());
    world.init_resource::<LiveAreaRecords>();
    world.init_resource::<OutpostSecurity>();
    world.init_resource::<Messages<ActorDefeated>>();
    world.insert_resource(test_journal());
    insert_pickup_stubs(&mut world);
    world
}

fn fresh_encounter(
    world: &mut World,
    id: EncounterId,
    class: EncounterClass,
    transform: Transform,
    health: f64,
    area: Area,
) -> Entity {
    world
        .spawn((
            id,
            class,
            transform,
            Health::new(health),
            CorpseLoot::empty(area),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ))
        .id()
}

fn authored_transform(placements: &Placements, id: ContentId) -> Transform {
    let entry = placements
        .encounters()
        .find(|entry| entry.id == id)
        .expect("authored encounter exists");
    Transform::from_translation(entry.position.into())
        .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()))
}

fn despawn_area(world: &mut World, area: Area) {
    let entities: Vec<Entity> = world
        .query::<(Entity, &CorpseLoot)>()
        .iter(world)
        .filter_map(|(entity, loot)| (loot.area == area).then_some(entity))
        .collect();
    for entity in entities {
        world.despawn(entity);
    }
}

fn contributed_reward(amount: u16) -> ExperienceReward {
    let mut reward = ExperienceReward::new(amount);
    reward.player_contributed = true;
    reward
}

fn moth_flight(home: Transform) -> crate::gullet_moth::BoundedFlight {
    crate::gullet_moth::BoundedFlight::new(
        home,
        crate::enemy::Bite {
            range: 1.0,
            windup: 0.5,
            recovery: 0.5,
            damage: 5,
        },
        3.0,
    )
}

struct LiveFixture {
    worm: Entity,
    moth: Entity,
    settled_moth: Entity,
    guard: Entity,
    nemi: Entity,
    isera: Entity,
    vey: Entity,
    tovan: Entity,
    caravan: Entity,
    gate: Entity,
    player: Entity,
    worm_home: Transform,
    moth_home: Transform,
    guard_home: Transform,
    nemi_pose: Vec3,
    isera_pose: Vec3,
    vey_pose: Vec3,
    mid_fall: Vec3,
    settled_pose: Vec3,
    floor_y: f32,
    gate_y: f32,
    moth_loot: Vec<Pickup>,
    settled_loot: Vec<Pickup>,
    vey_homebound: crate::crossing::village::SavedHomebound,
    captured_flee: SavedFleeState,
}

fn stage_live_encounters(
    world: &mut World,
    placements: &Placements,
) -> (
    Entity,
    Entity,
    Entity,
    Vec3,
    Vec3,
    Vec3,
    f32,
    Vec<Pickup>,
    Vec<Pickup>,
    Transform,
    Transform,
) {
    let worm_id = ContentId::new("worm_nest_vestibule_west_worm");
    let moth_id = ContentId::new("worm_nest_vaulted_west_moth");
    let worm_home = authored_transform(placements, worm_id);
    let moth_home = authored_transform(placements, moth_id);
    let floor_y = moth_home.translation.y - crate::gullet_moth::HOVER_OFFSET;
    let worm_pose = worm_home.translation + Vec3::new(3.0, 0.5, 2.0);
    let mid_fall = Vec3::new(
        moth_home.translation.x + 1.0,
        floor_y + 0.75,
        moth_home.translation.z + 1.0,
    );
    let worm = world
        .spawn((
            EncounterId::Added(worm_id),
            EncounterClass::Disposable,
            Transform::from_translation(worm_pose),
            Health::new(51.0),
            CorpseLoot::empty(Area::WormNest),
            contributed_reward(10),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(worm)
        .expect("worm health")
        .set_current(7.5);
    let moth_loot = vec![Pickup {
        item: ItemKind::Mycelium,
        quantity: 2,
    }];
    let moth = world
        .spawn((
            EncounterId::Added(moth_id),
            EncounterClass::Disposable,
            crate::gullet_moth::GulletMoth,
            moth_flight(moth_home),
            Transform::from_translation(mid_fall),
            Health::new(40.0),
            CorpseLoot {
                stacks: moth_loot.clone(),
                area: Area::WormNest,
            },
            contributed_reward(10),
            Collider::sphere(0.5),
            Dead,
            crate::gullet_moth::CorpseDrop {
                start_y: floor_y + crate::gullet_moth::HOVER_OFFSET,
                target_y: floor_y + crate::gullet_moth::CORPSE_GROUND_OFFSET,
                elapsed: 0.2,
                duration: 0.45,
            },
        ))
        .id();
    let east_home = authored_transform(placements, ContentId::new("worm_nest_vaulted_east_moth"));
    let east_floor = east_home.translation.y - crate::gullet_moth::HOVER_OFFSET;
    let settled_pose = Vec3::new(
        east_home.translation.x + 0.5,
        east_floor + crate::gullet_moth::CORPSE_GROUND_OFFSET,
        east_home.translation.z - 0.5,
    );
    let settled_loot = vec![Pickup {
        item: ItemKind::Scrap,
        quantity: 1,
    }];
    let settled_moth = world
        .spawn((
            EncounterId::Added(ContentId::new("worm_nest_vaulted_east_moth")),
            EncounterClass::Disposable,
            crate::gullet_moth::GulletMoth,
            moth_flight(east_home),
            Transform::from_translation(settled_pose),
            Health::new(40.0),
            CorpseLoot {
                stacks: settled_loot.clone(),
                area: Area::WormNest,
            },
            ExperienceReward::new(10),
            Collider::sphere(0.5),
            Dead,
        ))
        .id();
    (
        worm,
        moth,
        settled_moth,
        worm_pose,
        mid_fall,
        settled_pose,
        floor_y,
        moth_loot,
        settled_loot,
        worm_home,
        moth_home,
    )
}

fn stage_live_people(
    world: &mut World,
    placements: &Placements,
) -> (
    Entity,
    Entity,
    Entity,
    Entity,
    Entity,
    Entity,
    Entity,
    Entity,
    Vec3,
    Vec3,
    Vec3,
    Vec3,
    f32,
    SavedFleeState,
    crate::crossing::village::SavedHomebound,
) {
    use crate::combat::HealthRecovery;
    let guard_home = placements.guard_post(GuardPost::West).home();
    let guard_pose = guard_home.translation + Vec3::X * 2.0;
    let guard = world
        .spawn((
            EncounterId::Guard(GuardPost::West),
            EncounterClass::Consequential,
            NpcId::Sella,
            Transform::from_translation(guard_pose),
            Health::new(140.0),
            HealthRecovery::character(2.0),
            CorpseLoot::empty(Area::Surface),
            contributed_reward(50),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(guard)
        .expect("guard health")
        .set_current(33.0);
    let nemi_pose = Vec3::new(4.0, 0.9, -3.0);
    let mut nemi_flee = FleeState::civilian();
    nemi_flee.set_residence(Vec3::new(9.0, 0.0, 9.0), None);
    let nemi = world
        .spawn((
            Nemi,
            NpcId::Nemi,
            Transform::from_translation(nemi_pose),
            Health::new(84.0),
            HealthRecovery::character(2.0),
            nemi_flee,
            contributed_reward(35),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(nemi)
        .expect("Nemi health")
        .set_current(20.0);
    let captured_flee = world
        .get::<FleeState>(nemi)
        .expect("Nemi flee state")
        .snapshot();
    let isera_pose = Vec3::new(-6.0, 0.9, 12.0);
    let mut isera_flee = FleeState::civilian();
    isera_flee.set_residence(Vec3::new(-6.0, 0.9, 14.0), None);
    let isera = world
        .spawn((
            NpcId::Isera,
            Transform::from_translation(isera_pose).with_scale(Vec3::splat(1.09)),
            Health::new(64.0),
            HealthRecovery::character(2.0),
            isera_flee,
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(isera)
        .expect("Isera health")
        .set_current(11.0);
    let mut tovan = crate::crossing::tovan_merchant();
    tovan.apply_saved(&SavedMerchant {
        stock: BTreeMap::from([(ItemKind::Scrap, 3)]),
        purse: 123,
        restock_started_day: Some(2),
    });
    let tovan_entity = world
        .spawn((
            NpcId::Tovan,
            Transform::from_translation(Vec3::new(-9.0, 0.9, 12.0)),
            Health::new(70.0),
            HealthRecovery::character(2.0),
            FleeState::civilian(),
            tovan,
            Collider::sphere(0.5),
        ))
        .id();
    let caravan = world
        .spawn(crate::crossing::Caravan::new(
            crate::crossing::Arrival::Moving,
            12.5,
        ))
        .id();
    let player = world.spawn((Player::default(), Experience(17))).id();
    let vey_pose = Vec3::new(-20.0, 0.9, 20.0);
    let vey_homebound = crate::crossing::village::SavedHomebound {
        next: 2,
        delay_seconds: 0.7,
    };
    let vey = world
        .spawn((
            NpcId::Vey,
            Transform::from_translation(vey_pose).with_scale(Vec3::splat(0.97)),
            Health::new(55.0),
            HealthRecovery::character(2.0),
            FleeState::civilian(),
            crate::crossing::village::Homebound::for_npc(NpcId::Vey, &vey_homebound),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(vey)
        .expect("Vey health")
        .set_current(19.0);
    let gate = world
        .spawn((
            crate::crossing::CrossingGate::new(0.0),
            Transform::from_translation(crate::crossing::GATE_CENTER),
        ))
        .id();
    let gate_y = {
        let (mut gate, mut transform) = world
            .query::<(&mut crate::crossing::CrossingGate, &mut Transform)>()
            .single_mut(world)
            .expect("the staged gate");
        gate.restore(1.25, &mut transform);
        transform.translation.y
    };
    (
        guard,
        nemi,
        isera,
        tovan_entity,
        caravan,
        player,
        vey,
        gate,
        guard_pose,
        nemi_pose,
        isera_pose,
        vey_pose,
        gate_y,
        captured_flee,
        vey_homebound,
    )
}

fn stage_live_originals(world: &mut World) -> LiveFixture {
    let placements = crate::content::test_placements().clone();
    let (
        worm,
        moth,
        settled_moth,
        _worm_pose,
        mid_fall,
        settled_pose,
        floor_y,
        moth_loot,
        settled_loot,
        worm_home,
        moth_home,
    ) = stage_live_encounters(world, &placements);
    let (
        guard,
        nemi,
        isera,
        tovan,
        caravan,
        player,
        vey,
        gate,
        _guard_pose,
        nemi_pose,
        isera_pose,
        vey_pose,
        gate_y,
        captured_flee,
        vey_homebound,
    ) = stage_live_people(world, &placements);
    world.resource_mut::<OutpostSecurity>().hostile = true;
    LiveFixture {
        worm,
        moth,
        settled_moth,
        guard,
        nemi,
        isera,
        vey,
        tovan,
        caravan,
        gate,
        player,
        worm_home,
        moth_home,
        guard_home: placements.guard_post(GuardPost::West).home(),
        nemi_pose,
        isera_pose,
        vey_pose,
        mid_fall,
        settled_pose,
        floor_y,
        gate_y,
        moth_loot,
        settled_loot,
        vey_homebound,
        captured_flee,
    }
}

struct FreshFixture {
    worm: Entity,
    moth: Entity,
    settled_moth: Entity,
    guard: Entity,
    nemi: Entity,
    isera: Entity,
    vey: Entity,
    tovan: Entity,
    caravan: Entity,
    gate: Entity,
    wagons: [Entity; 2],
    worm_pose: Transform,
    guard_pose: Transform,
}

fn spawn_live_fresh(world: &mut World, fixture: &LiveFixture) -> FreshFixture {
    use crate::combat::HealthRecovery;
    // Fresh spawns sit at the authored post, already grounded against
    // the terrain; the offset heights stand in for that correction.
    let worm_pose = fixture
        .worm_home
        .with_translation(fixture.worm_home.translation + Vec3::Y * 0.37);
    let worm = fresh_encounter(
        world,
        EncounterId::Added(ContentId::new("worm_nest_vestibule_west_worm")),
        EncounterClass::Disposable,
        worm_pose,
        51.0,
        Area::WormNest,
    );
    let moth = world
        .spawn((
            EncounterId::Added(ContentId::new("worm_nest_vaulted_west_moth")),
            EncounterClass::Disposable,
            crate::gullet_moth::GulletMoth,
            moth_flight(fixture.moth_home),
            fixture.moth_home,
            Health::new(40.0),
            CorpseLoot::empty(Area::WormNest),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ))
        .id();
    let settled_moth = world
        .spawn((
            EncounterId::Added(ContentId::new("worm_nest_vaulted_east_moth")),
            EncounterClass::Disposable,
            crate::gullet_moth::GulletMoth,
            moth_flight(fixture.moth_home),
            fixture.moth_home,
            Health::new(40.0),
            CorpseLoot::empty(Area::WormNest),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ))
        .id();
    let guard_pose = fixture
        .guard_home
        .with_translation(fixture.guard_home.translation + Vec3::Y * 0.41);
    let guard = fresh_encounter(
        world,
        EncounterId::Guard(GuardPost::West),
        EncounterClass::Consequential,
        guard_pose,
        140.0,
        Area::Surface,
    );
    world
        .entity_mut(guard)
        .insert(HealthRecovery::character(2.0));
    let nemi = world
        .spawn((
            Nemi,
            NpcId::Nemi,
            Transform::default(),
            Health::new(84.0),
            HealthRecovery::character(2.0),
            FleeState::civilian(),
            ExperienceReward::new(35),
            Collider::sphere(0.5),
        ))
        .id();
    let isera = world
        .spawn((
            NpcId::Isera,
            Transform::default(),
            Health::new(64.0),
            HealthRecovery::character(2.0),
            FleeState::civilian(),
            Collider::sphere(0.5),
        ))
        .id();
    let tovan = world
        .spawn((
            NpcId::Tovan,
            Transform::default(),
            Health::new(70.0),
            HealthRecovery::character(2.0),
            FleeState::civilian(),
            crate::crossing::tovan_merchant(),
            Collider::sphere(0.5),
        ))
        .id();
    let caravan = world
        .spawn(crate::crossing::Caravan::new(
            crate::crossing::Arrival::Waiting,
            0.0,
        ))
        .id();
    // A travelling villager: still a wagon child, with none of the
    // components parking would have given it yet.
    let wagon = world.spawn_empty().id();
    let mut vey = Entity::PLACEHOLDER;
    world.entity_mut(wagon).with_children(|parent| {
        vey = parent
            .spawn((
                NpcId::Vey,
                Transform::from_xyz(-2.38, 0.0, -0.2).with_scale(Vec3::splat(0.97)),
                Health::new(55.0),
                HealthRecovery::character(2.0),
                crate::crossing::CaravanBody {
                    size: Vec3::new(0.67, 1.66, 0.6),
                    npc: Some(NpcId::Vey),
                },
                Collider::sphere(0.5),
            ))
            .id();
    });
    let gate = world
        .spawn((
            crate::crossing::CrossingGate::new(0.0),
            Transform::from_translation(crate::crossing::GATE_CENTER),
        ))
        .id();
    let wagons = [0, 1].map(|index| {
        world
            .spawn((
                crate::crossing::WagonUnit::new(index, 0.0, false),
                Transform::from_xyz(-30.0, -1.46, 34.2),
            ))
            .id()
    });
    FreshFixture {
        worm,
        moth,
        settled_moth,
        guard,
        nemi,
        isera,
        vey,
        tovan,
        caravan,
        gate,
        wagons,
        worm_pose,
        guard_pose,
    }
}

fn assert_live_rebuilt(world: &World, fixture: &LiveFixture, fresh: &FreshFixture) {
    assert_eq!(
        world
            .get::<Health>(fresh.worm)
            .expect("worm health")
            .current(),
        7.5
    );
    assert_eq!(
        world.get::<Transform>(fresh.worm).expect("worm pose"),
        &fresh.worm_pose,
        "re-entry keeps the fresh grounded post, not the captured pose"
    );
    assert!(
        world
            .get::<ExperienceReward>(fresh.worm)
            .expect("worm reward")
            .player_contributed
    );
    assert_eq!(
        world
            .get::<Transform>(fresh.moth)
            .expect("moth pose")
            .translation,
        fixture.mid_fall
    );
    assert!(world.get::<Dead>(fresh.moth).is_some());
    assert!(world.get::<Collider>(fresh.moth).is_none());
    assert_eq!(
        world
            .get::<CorpseLoot>(fresh.moth)
            .expect("moth loot")
            .stacks,
        fixture.moth_loot
    );
    let drop = world
        .get::<crate::gullet_moth::CorpseDrop>(fresh.moth)
        .expect("moth corpse resumes its interrupted fall");
    assert_eq!(
        drop.start_y,
        fixture.floor_y + crate::gullet_moth::HOVER_OFFSET
    );
    assert_eq!(
        drop.elapsed, 0.2,
        "the interrupted fall resumes, not restarts"
    );
    assert_eq!(
        drop.target_y,
        fixture.floor_y + crate::gullet_moth::CORPSE_GROUND_OFFSET
    );
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh.moth)
            .is_some()
    );
    assert_eq!(
        world
            .get::<Transform>(fresh.settled_moth)
            .expect("settled moth pose")
            .translation,
        fixture.settled_pose
    );
    assert!(world.get::<Dead>(fresh.settled_moth).is_some());
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh.settled_moth)
            .is_some()
    );
    assert!(
        world
            .get::<crate::gullet_moth::CorpseDrop>(fresh.settled_moth)
            .is_none(),
        "a corpse that settled before capture stays settled"
    );
    assert_eq!(
        world
            .get::<CorpseLoot>(fresh.settled_moth)
            .expect("settled moth loot")
            .stacks,
        fixture.settled_loot
    );
    assert_eq!(
        world.get::<Transform>(fresh.guard).expect("guard pose"),
        &fresh.guard_pose,
        "re-entry keeps the fresh grounded guard post"
    );
    assert_eq!(
        world
            .get::<Health>(fresh.guard)
            .expect("guard health")
            .current(),
        140.0
    );
}

#[test]
fn dead_sawjaw_corpse_drop_resumes_and_falls_back_on_area_restore() {
    use crate::sawjaw::{CORPSE_GROUND_OFFSET, Sawjaw, SawjawBounds, SawjawFlight};

    let mut world = World::new();
    world.init_resource::<LiveAreaRecords>();
    let floor_y = -1.46;
    let bite = crate::content::test_enemies()
        .get(crate::content::EnemyArchetype::Sawjaw.id())
        .expect("shipped sawjaw")
        .melee(0.0)
        .bite;
    let roost_home = Transform::from_xyz(-19.0, 5.26, 196.0);
    let make_flight =
        || SawjawFlight::with_bounds(roost_home, floor_y, bite, 3.8, SawjawBounds::bat_cave());

    let falling_id = EncounterId::Added(ContentId::new("sawjaw_falling"));
    let hanging_id = EncounterId::Added(ContentId::new("sawjaw_hanging"));
    let settled_id = EncounterId::Added(ContentId::new("sawjaw_settled"));
    let settled_y = floor_y + CORPSE_GROUND_OFFSET;

    let spawn_bat = |world: &mut World, id: EncounterId, y: f32| {
        world
            .spawn((
                id,
                EncounterClass::Disposable,
                Sawjaw,
                make_flight(),
                Transform::from_xyz(-19.0, y, 196.0),
                Health::new(30.0),
                CorpseLoot {
                    stacks: vec![Pickup {
                        item: ItemKind::GulletMembrane,
                        quantity: 1,
                    }],
                    area: Area::Surface,
                },
                ExperienceReward::new(45),
                Collider::sphere(0.3),
            ))
            .id()
    };

    // 1. Capture a dead falling Sawjaw (with active CorpseDrop), a dead hanging Sawjaw
    //    (without CorpseDrop, exercising the restore fallback), and an already-settled corpse.
    let falling = spawn_bat(&mut world, falling_id, 2.5);
    world.entity_mut(falling).insert((
        Dead,
        crate::enemy::CorpseDrop {
            start_y: roost_home.translation.y,
            target_y: settled_y,
            elapsed: 0.25,
            duration: 0.65,
        },
    ));
    let hanging = spawn_bat(&mut world, hanging_id, roost_home.translation.y);
    world.entity_mut(hanging).insert(Dead);
    let settled = spawn_bat(&mut world, settled_id, settled_y);
    world.entity_mut(settled).insert(Dead);

    capture_area_records(&mut world, Area::Surface);
    for entity in [falling, hanging, settled] {
        world.despawn(entity);
    }

    // 2. Rebuild fresh living entities at the roost and restore live records.
    let fresh_falling = spawn_bat(&mut world, falling_id, roost_home.translation.y);
    let fresh_hanging = spawn_bat(&mut world, hanging_id, roost_home.translation.y);
    let fresh_settled = spawn_bat(&mut world, settled_id, roost_home.translation.y);
    restore_area_records(&mut world, Area::Surface, LiveRestoreMode::Reentry);

    let resumed = world
        .get::<crate::enemy::CorpseDrop>(fresh_falling)
        .expect("interrupted sawjaw fall must resume");
    assert_eq!(resumed.start_y, roost_home.translation.y);
    assert_eq!(resumed.target_y, settled_y);
    assert_eq!(resumed.elapsed, 0.25);
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh_falling)
            .is_some()
    );
    assert!(world.get::<Collider>(fresh_falling).is_none());

    let fallback = world
        .get::<crate::enemy::CorpseDrop>(fresh_hanging)
        .expect("dead hanging sawjaw without saved drop must fall to floor");
    assert_eq!(fallback.start_y, roost_home.translation.y);
    assert_eq!(fallback.target_y, settled_y);
    assert_eq!(fallback.elapsed, 0.0);
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh_hanging)
            .is_some()
    );
    assert!(world.get::<Collider>(fresh_hanging).is_none());

    assert!(
        world
            .get::<crate::enemy::CorpseDrop>(fresh_settled)
            .is_none(),
        "already-settled sawjaw corpse must not start a second drop"
    );
    assert!(
        world
            .get::<crate::combat::RestoredCorpse>(fresh_settled)
            .is_some()
    );
}

fn assert_live_people_rebuilt(
    world: &World,
    fixture: &LiveFixture,
    fresh: &FreshFixture,
    defeats: &mut bevy::ecs::message::MessageCursor<ActorDefeated>,
) {
    assert_eq!(
        world
            .get::<Transform>(fresh.nemi)
            .expect("Nemi pose")
            .translation,
        fixture.nemi_pose
    );
    assert_eq!(
        world
            .get::<Health>(fresh.nemi)
            .expect("Nemi health")
            .current(),
        84.0
    );
    assert_eq!(
        world
            .get::<FleeState>(fresh.nemi)
            .expect("Nemi flee")
            .snapshot(),
        fixture.captured_flee
    );
    assert!(
        world
            .get::<ExperienceReward>(fresh.nemi)
            .expect("Nemi reward")
            .player_contributed
    );
    assert_eq!(
        world
            .get::<Transform>(fresh.isera)
            .expect("Isera pose")
            .translation,
        fixture.isera_pose
    );
    assert_eq!(
        world
            .get::<Health>(fresh.isera)
            .expect("Isera health")
            .current(),
        64.0
    );
    assert_eq!(
        world
            .get::<Transform>(fresh.isera)
            .expect("Isera pose")
            .scale,
        Vec3::splat(1.09),
        "a settled villager keeps her spawned scale"
    );
    assert_eq!(
        world
            .get::<crate::crossing::village::Homebound>(fresh.vey)
            .expect("Vey resumes walking home")
            .snapshot(),
        fixture.vey_homebound
    );
    assert!(world.get::<FleeState>(fresh.vey).is_some());
    assert!(world.get::<ChildOf>(fresh.vey).is_none());
    assert_eq!(
        world
            .get::<Transform>(fresh.vey)
            .expect("Vey pose")
            .translation,
        fixture.vey_pose
    );
    assert_eq!(
        world.get::<Transform>(fresh.vey).expect("Vey pose").scale,
        Vec3::splat(0.97)
    );
    assert_eq!(
        world
            .get::<Health>(fresh.vey)
            .expect("Vey health")
            .current(),
        55.0
    );
    assert_eq!(
        world
            .get::<crate::crossing::CrossingGate>(fresh.gate)
            .expect("gate")
            .elapsed(),
        1.25
    );
    assert_eq!(
        world
            .get::<Transform>(fresh.gate)
            .expect("gate pose")
            .translation
            .y,
        fixture.gate_y
    );
    for wagon in fresh.wagons {
        let unit = world
            .get::<crate::crossing::WagonUnit>(wagon)
            .expect("wagon");
        assert!(
            unit.distance() > 0.0,
            "wagon posed at the captured route distance"
        );
        assert!(unit.walking());
        assert_ne!(
            world
                .get::<Transform>(wagon)
                .expect("wagon pose")
                .translation
                .z,
            34.2,
            "both routes first travel along z from their staging points"
        );
    }
    let merchant = world.get::<Merchant>(fresh.tovan).expect("Tovan stock");
    assert_eq!(merchant.stock_of(ItemKind::Scrap), 3);
    assert_eq!(merchant.purse(), 123);
    assert_eq!(merchant.restock_started_day(), Some(2));
    assert_eq!(
        world
            .get::<crate::crossing::Caravan>(fresh.caravan)
            .expect("caravan")
            .snapshot(),
        crate::crossing::SavedCaravan {
            arrival: crate::crossing::Arrival::Moving,
            distance: 12.5,
        }
    );
    assert!(world.resource::<OutpostSecurity>().hostile);
    assert_eq!(
        world
            .get::<Experience>(fixture.player)
            .expect("player XP")
            .0,
        17
    );
    assert!(
        !world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::CaravanArrived)
    );
    assert_eq!(
        defeats
            .read(world.resource::<Messages<ActorDefeated>>())
            .count(),
        0
    );
}

#[test]
fn live_records_rebuild_absent_areas_without_awarding_credit() {
    let mut world = live_world();
    let fixture = stage_live_originals(&mut world);
    let mut defeats = world
        .resource::<Messages<ActorDefeated>>()
        .get_cursor_current();

    capture_area_records(&mut world, Area::WormNest);
    capture_area_records(&mut world, Area::Surface);
    for entity in [
        fixture.worm,
        fixture.moth,
        fixture.settled_moth,
        fixture.guard,
        fixture.nemi,
        fixture.isera,
        fixture.vey,
        fixture.tovan,
        fixture.caravan,
        fixture.gate,
    ] {
        world.despawn(entity);
    }
    let fresh = spawn_live_fresh(&mut world, &fixture);
    world.resource_mut::<OutpostSecurity>().hostile = false;

    restore_area_records(&mut world, Area::WormNest, LiveRestoreMode::Reentry);
    restore_area_records(&mut world, Area::Surface, LiveRestoreMode::Reentry);

    assert_live_rebuilt(&world, &fixture, &fresh);
    assert_live_people_rebuilt(&world, &fixture, &fresh, &mut defeats);
    let records = world.resource::<LiveAreaRecords>();
    assert!(!records.is_absent(Area::WormNest));
    assert!(!records.is_absent(Area::Surface));
}

#[test]
fn live_recovery_restores_exact_health_and_pose_without_reentry_resets() {
    use crate::combat::HealthRecovery;
    let mut world = live_world();
    let placements = crate::content::test_placements().clone();
    let worm_id = ContentId::new("worm_nest_vestibule_west_worm");
    let worm_home = authored_transform(&placements, worm_id);
    let worm_pose = worm_home.translation + Vec3::new(3.0, 0.5, 2.0);
    let worm = world
        .spawn((
            EncounterId::Added(worm_id),
            EncounterClass::Disposable,
            Transform::from_translation(worm_pose),
            Health::new(51.0),
            CorpseLoot::empty(Area::WormNest),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(worm)
        .expect("worm health")
        .set_current(7.5);
    let guard_home = placements.guard_post(GuardPost::West).home();
    let guard_pose = guard_home.translation + Vec3::X * 2.0;
    let guard = world
        .spawn((
            EncounterId::Guard(GuardPost::West),
            EncounterClass::Consequential,
            Transform::from_translation(guard_pose),
            Health::new(140.0),
            HealthRecovery::character(2.0),
            CorpseLoot::empty(Area::Surface),
            ExperienceReward::new(50),
            Collider::sphere(0.5),
        ))
        .id();
    world
        .get_mut::<Health>(guard)
        .expect("guard health")
        .set_current(33.0);

    capture_area_records(&mut world, Area::WormNest);
    capture_area_records(&mut world, Area::Surface);
    world.despawn(worm);
    world.despawn(guard);

    let fresh_worm = fresh_encounter(
        &mut world,
        EncounterId::Added(worm_id),
        EncounterClass::Disposable,
        worm_home,
        51.0,
        Area::WormNest,
    );
    let fresh_guard = fresh_encounter(
        &mut world,
        EncounterId::Guard(GuardPost::West),
        EncounterClass::Consequential,
        guard_home,
        140.0,
        Area::Surface,
    );
    world
        .entity_mut(fresh_guard)
        .insert(HealthRecovery::character(2.0));

    restore_area_records(&mut world, Area::WormNest, LiveRestoreMode::Recovery);
    restore_area_records(&mut world, Area::Surface, LiveRestoreMode::Recovery);

    assert_eq!(
        world
            .get::<Health>(fresh_worm)
            .expect("worm health")
            .current(),
        7.5
    );
    assert_eq!(
        world
            .get::<Transform>(fresh_worm)
            .expect("worm pose")
            .translation,
        worm_pose
    );
    assert_eq!(
        world
            .get::<Health>(fresh_guard)
            .expect("guard health")
            .current(),
        33.0
    );
    assert_eq!(
        world
            .get::<Transform>(fresh_guard)
            .expect("guard pose")
            .translation,
        guard_pose
    );
}

#[test]
fn sleep_then_reentry_rebuilds_absent_worm_nest_from_records() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let worm_content = ContentId::new("worm_nest_vestibule_west_worm");
    let worm_id = EncounterId::Added(worm_content);
    let living = find_encounter(&mut world, worm_id);
    world
        .get_mut::<Health>(living)
        .expect("living worm health")
        .set_current(3.0);
    let drone_content = ContentId::new("worm_nest_brood_east_drone");
    let drone_id = EncounterId::Added(drone_content);
    let drone = find_encounter(&mut world, drone_id);
    world
        .get_mut::<Health>(drone)
        .expect("drone health")
        .set_current(0.0);
    world.entity_mut(drone).insert((
        Dead,
        CorpseLoot {
            stacks: vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 2,
            }],
            area: Area::WormNest,
        },
    ));
    for area in Area::VARIANTS
        .iter()
        .copied()
        .filter(|area| *area != Area::Surface)
    {
        capture_area_records(&mut world, area);
        despawn_area(&mut world, area);
    }
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.relay_last_kill = Some(0);
        clock.worm_nest_last_kill = None;
    }
    let mut renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();
    world.write_message(SleepWithoutSaving(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving system");

    assert_eq!(
        renewals
            .read(world.resource::<Messages<RenewArea>>())
            .count(),
        0,
        "absent areas renew through their records, not by spawning"
    );
    let absent_entities = world
        .query::<&CorpseLoot>()
        .iter(&world)
        .filter(|loot| loot.area != Area::Surface)
        .count();
    assert_eq!(absent_entities, 0);
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, 6);
    assert_eq!(clock.relay_last_kill, None);
    let records = world.resource::<LiveAreaRecords>();
    let nest = records.state(Area::WormNest);
    let living_record = nest
        .encounters
        .get(&worm_id)
        .expect("living record healed by sleep");
    assert_eq!(living_record.actor.health, living_record.actor.maximum);
    let drone_record = nest
        .encounters
        .get(&drone_id)
        .expect("dead record kept until renewal");
    assert!(drone_record.actor.dead);
    assert!(drone_record.corpse_loot.is_empty());
    assert!(
        records.state(Area::OldRelay).encounters.is_empty(),
        "due disposable records are dropped so the Area rebuilds fresh"
    );

    let placements = world.resource::<Placements>().clone();
    let maximum = world
        .resource::<LiveAreaRecords>()
        .state(Area::WormNest)
        .encounters[&worm_id]
        .actor
        .maximum;
    let fresh_worm = fresh_encounter(
        &mut world,
        worm_id,
        EncounterClass::Disposable,
        authored_transform(&placements, worm_content),
        maximum,
        Area::WormNest,
    );
    let fresh_drone = fresh_encounter(
        &mut world,
        drone_id,
        EncounterClass::Disposable,
        authored_transform(&placements, drone_content),
        maximum,
        Area::WormNest,
    );
    restore_area_records(&mut world, Area::WormNest, LiveRestoreMode::Reentry);

    let health = world
        .get::<Health>(fresh_worm)
        .expect("rebuilt worm health");
    assert_eq!(
        health.current(),
        health.maximum(),
        "sleep healed the absent record before re-entry"
    );
    assert!(world.get::<Dead>(fresh_drone).is_some());
    assert!(
        world
            .get::<CorpseLoot>(fresh_drone)
            .expect("drone loot")
            .is_empty(),
        "sleep swept the disposable corpse loot"
    );
    assert_eq!(
        world.get::<Visibility>(fresh_drone),
        Some(&Visibility::Hidden)
    );
}

#[test]
fn bed_save_carries_loose_pickups_from_absent_areas_without_duplicates() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let surface_drop = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 2,
            },
            PickupArea(Area::Surface),
            Transform::from_xyz(1.0, 0.5, 2.0),
        ))
        .id();
    let relay_drop = world
        .spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 3,
            },
            PickupArea(Area::OldRelay),
            Transform::from_xyz(-4.0, -9.0, 7.0),
        ))
        .id();
    let nest_drop = world
        .spawn((
            Pickup {
                item: ItemKind::MethanePouch,
                quantity: 1,
            },
            PickupArea(Area::WormNest),
            Transform::from_xyz(-100.0, -11.0, -80.0),
        ))
        .id();
    // An authored pickup in the nest rebuilds from the catalog, never
    // from the loose-pickup record, so it stays out of the checkpoint.
    let authored = world
        .spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 1,
            },
            PickupArea(Area::WormNest),
            PlacedPickup {
                id: ContentId::new("worm_nest_scrap"),
                area: Area::WormNest,
            },
            Transform::from_xyz(-99.0, -11.0, -79.0),
        ))
        .id();

    capture_area_records(&mut world, Area::OldRelay);
    capture_area_records(&mut world, Area::WormNest);
    // Resident capture supersedes a stale absent record for the same
    // stack instead of counting it twice.
    interact_with(&mut world, bed);
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("bed save succeeds")
            .pickups
            .len(),
        3,
        "resident pickups are not duplicated by their absent records"
    );
    for entity in [relay_drop, nest_drop] {
        world.despawn(entity);
    }

    interact_with(&mut world, bed);

    let expected = [
        SavedPickup {
            stack: Pickup {
                item: ItemKind::Battery,
                quantity: 2,
            },
            area: Area::Surface,
            position: [1.0, 0.5, 2.0],
        },
        SavedPickup {
            stack: Pickup {
                item: ItemKind::Scrap,
                quantity: 3,
            },
            area: Area::OldRelay,
            position: [-4.0, -9.0, 7.0],
        },
        SavedPickup {
            stack: Pickup {
                item: ItemKind::MethanePouch,
                quantity: 1,
            },
            area: Area::WormNest,
            position: [-100.0, -11.0, -80.0],
        },
    ];
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save succeeds")
        .clone();
    assert_eq!(checkpoint.pickups.len(), expected.len(), "no duplicates");
    for pickup in &expected {
        assert!(
            checkpoint.pickups.contains(pickup),
            "checkpoint missing {pickup:?}"
        );
    }
    assert!(world.get_entity(surface_drop).is_ok());
    assert!(world.get_entity(authored).is_ok());

    let loaded = read_save(&dir.path()).expect("disk checkpoint reloads");
    assert_eq!(loaded.pickups.len(), expected.len());
    for pickup in &expected {
        assert!(
            loaded.pickups.contains(pickup),
            "reloaded missing {pickup:?}"
        );
    }
}

#[test]
fn live_reentry_restores_only_the_requested_area_pickups_and_keeps_collected_stock_gone() {
    let mut world = live_world();
    let shared = Vec3::new(1.0, 2.0, 3.0);
    let shared_stack = Pickup {
        item: ItemKind::Scrap,
        quantity: 2,
    };
    let surface_drop = world
        .spawn((
            shared_stack,
            PickupArea(Area::Surface),
            Transform::from_translation(shared),
        ))
        .id();
    let nest_drop = world
        .spawn((
            shared_stack,
            PickupArea(Area::WormNest),
            Transform::from_translation(shared),
        ))
        .id();
    // An initial loose supply the player gathered before leaving: the
    // record must not bring it back on re-entry.
    let nest_supply = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 1,
            },
            PickupArea(Area::WormNest),
            Transform::from_xyz(4.0, 2.0, 3.0),
        ))
        .id();
    let authored = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 3,
            },
            PickupArea(Area::WormNest),
            PlacedPickup {
                id: ContentId::new("worm_nest_batteries"),
                area: Area::WormNest,
            },
            Transform::from_xyz(5.0, 2.0, 3.0),
        ))
        .id();
    world.despawn(nest_supply);
    capture_area_records(&mut world, Area::WormNest);
    capture_area_records(&mut world, Area::Surface);
    for entity in [surface_drop, nest_drop, authored] {
        world.despawn(entity);
    }

    // A fresh build that replays the Surface stack at the shared pose
    // and re-seeds the collected supply, but misses the nest drop.
    let fresh_surface = world
        .spawn((
            shared_stack,
            PickupArea(Area::Surface),
            Transform::from_translation(shared),
        ))
        .id();
    let fresh_supply = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 1,
            },
            PickupArea(Area::WormNest),
            Transform::from_xyz(4.0, 2.0, 3.0),
        ))
        .id();
    let fresh_authored = world
        .spawn((
            Pickup {
                item: ItemKind::Battery,
                quantity: 3,
            },
            PickupArea(Area::WormNest),
            PlacedPickup {
                id: ContentId::new("worm_nest_batteries"),
                area: Area::WormNest,
            },
            Transform::from_xyz(5.0, 2.0, 3.0),
        ))
        .id();

    restore_area_records(&mut world, Area::WormNest, LiveRestoreMode::Reentry);
    world.flush();

    let records = world.resource::<LiveAreaRecords>();
    assert_eq!(
        records.state(Area::WormNest).pickups,
        vec![SavedPickup {
            stack: shared_stack,
            area: Area::WormNest,
            position: shared.to_array(),
        }],
        "only the nest drop at the shared pose was recorded for the nest"
    );
    assert!(
        world.get_entity(fresh_supply).is_err(),
        "collected initial supply stays gone"
    );
    assert!(
        world.get_entity(fresh_surface).is_ok(),
        "the other Area is untouched"
    );
    assert!(
        world.get_entity(fresh_authored).is_ok(),
        "authored left alone"
    );
    // The recorded nest drop the fresh build missed respawns as a full
    // pickup entity under its owning Area, scene attached.
    let restored_nest = {
        let mut query = world.query::<(Entity, &Pickup, &PickupArea, Option<&PlacedPickup>)>();
        query
            .iter(&world)
            .find_map(|(entity, stack, owner, placed)| {
                (placed.is_none() && owner.0 == Area::WormNest && *stack == shared_stack)
                    .then_some(entity)
            })
            .expect("recorded nest drop respawned")
    };
    assert_eq!(
        world.get::<PickupArea>(restored_nest).map(|owner| owner.0),
        Some(Area::WormNest)
    );
    assert!(
        world.get::<WorldAssetRoot>(restored_nest).is_some(),
        "restored with its pickup scene"
    );

    restore_area_records(&mut world, Area::Surface, LiveRestoreMode::Reentry);
    // A second restore of the same Area changes nothing.
    restore_area_records(&mut world, Area::WormNest, LiveRestoreMode::Reentry);
    let loose: Vec<_> = {
        let mut query = world.query::<(&Pickup, &PickupArea, Option<&PlacedPickup>, &Transform)>();
        query
            .iter(&world)
            .filter_map(|(stack, owner, placed, transform)| {
                placed
                    .is_none()
                    .then_some((*stack, owner.0, transform.translation.to_array()))
            })
            .collect()
    };
    assert_eq!(
        loose.len(),
        2,
        "one remaining stack per Area, no duplicates"
    );
    assert!(loose.contains(&(shared_stack, Area::Surface, shared.to_array())));
    assert!(loose.contains(&(shared_stack, Area::WormNest, shared.to_array())));
}

#[test]
fn bed_save_merges_absent_records_and_failed_save_preserves_live_state() {
    let dir = TestDirectory::new();
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, _, _) = bed_world_with_placements(dir.path(), placements);
    let broodmother_id = EncounterId::Added(ContentId::new("worm_nest_broodmother"));
    let broodmother = find_encounter(&mut world, broodmother_id);
    let brood_loot = vec![Pickup {
        item: ItemKind::Mycelium,
        quantity: 2,
    }];
    world
        .get_mut::<Health>(broodmother)
        .expect("broodmother health")
        .set_current(0.0);
    world.entity_mut(broodmother).insert((
        Dead,
        CorpseLoot {
            stacks: brood_loot.clone(),
            area: Area::WormNest,
        },
    ));
    let trail_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    let trail = find_encounter(&mut world, trail_id);
    world
        .get_mut::<Health>(trail)
        .expect("trail worm health")
        .set_current(9.0);
    world
        .get_mut::<ExperienceReward>(trail)
        .expect("trail worm reward")
        .player_contributed = true;
    capture_area_records(&mut world, Area::WormNest);
    capture_area_records(&mut world, Area::Surface);
    despawn_area(&mut world, Area::WormNest);
    world.despawn(trail);

    // A failed save comes first, while the absent records still carry
    // their pre-sleep wounds: committing live sleep effects here would
    // heal the trail worm's record even though no checkpoint was written.
    let records_before = world.resource::<LiveAreaRecords>().clone();
    world.insert_resource(SaveSlot::open(None));
    interact_with(&mut world, bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(
        world.resource::<LiveAreaRecords>(),
        &records_before,
        "a failed save must not commit live sleep effects"
    );
    assert_eq!(world.resource::<RespawnClock>().day, 0);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));

    interact_with(&mut world, bed);
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save succeeds")
        .clone();
    assert!(checkpoint.encounters[&broodmother_id].actor.dead);
    assert_eq!(checkpoint.corpse_loot[&broodmother_id], brood_loot);
    assert!(!checkpoint.encounters[&trail_id].actor.dead);
    assert!(
        checkpoint
            .experience
            .encounter_contributions
            .contains(&trail_id)
    );

    // The merged checkpoint also survives the disk round trip and
    // rebuilds the absent actors on load.
    let loaded = read_save(&dir.path()).expect("disk checkpoint reloads");
    assert!(loaded.encounters[&broodmother_id].actor.dead);
    assert_eq!(loaded.corpse_loot[&broodmother_id], brood_loot);
    assert!(
        loaded
            .experience
            .encounter_contributions
            .contains(&trail_id)
    );
    let fresh_dir = TestDirectory::new();
    let (mut fresh, _, _, _) = bed_world_with_placements(fresh_dir.path(), placements);
    fresh.insert_resource(RunSave(Some(Arc::new(loaded))));
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    let fresh_brood = find_encounter(&mut fresh, broodmother_id);
    assert!(fresh.get::<Dead>(fresh_brood).is_some());
    assert_eq!(
        fresh
            .get::<CorpseLoot>(fresh_brood)
            .expect("broodmother loot")
            .stacks,
        brood_loot
    );
    let fresh_trail = find_encounter(&mut fresh, trail_id);
    assert!(
        fresh
            .get::<ExperienceReward>(fresh_trail)
            .expect("trail worm reward")
            .player_contributed
    );
}

#[test]
fn apply_sleep_renews_absent_records_and_pickups_without_touching_consequential() {
    let mut world = live_world();
    let placements = crate::content::test_placements().clone();
    let disposable_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    let disposable = world
        .spawn((
            disposable_id,
            EncounterClass::Disposable,
            Transform::default(),
            Health::new(40.0),
            CorpseLoot::new(ItemKind::Scrap, Area::Surface),
            ExperienceReward::new(10),
            Dead,
        ))
        .id();
    let guard_id = EncounterId::Guard(GuardPost::West);
    let guard = world
        .spawn((
            guard_id,
            EncounterClass::Consequential,
            Transform::default(),
            Health::new(140.0),
            CorpseLoot::new(ItemKind::Scrap, Area::Surface),
            ExperienceReward::new(50),
            Dead,
        ))
        .id();
    let npc = world
        .spawn((
            NpcId::Isera,
            Transform::default(),
            Health::new(64.0),
            FleeState::civilian(),
        ))
        .id();
    world
        .get_mut::<Health>(npc)
        .expect("NPC health")
        .set_current(8.0);
    let mut merchant = crate::crossing::tovan_merchant();
    merchant.apply_saved(&SavedMerchant {
        stock: BTreeMap::from([(ItemKind::Scrap, 1)]),
        purse: 999,
        restock_started_day: Some(0),
    });
    let trader = world.spawn(merchant).id();

    capture_area_records(&mut world, Area::Surface);
    for entity in [disposable, guard, npc, trader] {
        world.despawn(entity);
    }
    let mut records = world.resource::<LiveAreaRecords>().clone();
    let renewing = placements
        .renewing_pickups(Area::Surface)
        .next()
        .expect("a renewing Surface pickup")
        .id;
    let kept = placements
        .pickups()
        .find(|entry| !entry.renews)
        .expect("a non-renewing pickup")
        .id;
    let mut collected = CollectedPickups(BTreeSet::from([renewing, kept]));

    records.apply_sleep(RESTOCK_DAYS, &[Area::Surface], &placements, &mut collected);

    assert!(!collected.0.contains(&renewing));
    assert!(collected.0.contains(&kept));
    let state = records.state(Area::Surface);
    assert!(!state.encounters.contains_key(&disposable_id));
    let guard_record = state
        .encounters
        .get(&guard_id)
        .expect("consequential record survives renewal");
    assert_eq!(
        guard_record.corpse_loot,
        vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 1
        }]
    );
    let npc_record = state.npcs.get(&NpcId::Isera).expect("NPC record healed");
    assert_eq!(npc_record.actor.health, npc_record.actor.maximum);
    let merchant_record = state
        .merchants
        .get(&ContentId::new("tovan"))
        .expect("merchant record restocked");
    let baseline = crate::crossing::tovan_merchant();
    assert_eq!(
        merchant_record.stock_of(ItemKind::MethanePouch),
        baseline.stock_of(ItemKind::MethanePouch)
    );
    assert_eq!(merchant_record.purse(), baseline.base_purse());
    assert_eq!(merchant_record.restock_started_day(), None);
}

fn stage_dead(world: &mut World, entity: Entity, area: Area, stacks: Vec<Pickup>) {
    world
        .get_mut::<Health>(entity)
        .expect("staged health")
        .set_current(0.0);
    world
        .entity_mut(entity)
        .insert((Dead, CorpseLoot { stacks, area }));
}

struct SurfaceStaging {
    nemi: Entity,
    innkeeper: Entity,
    merchant: Entity,
    surface_drop: Entity,
    relay_victim: EncounterId,
    surface_disposable: EncounterId,
    renewing_pickup: ContentId,
    merchant_id: ContentId,
    experience: Experience,
    level: crate::level::Level,
}

/// Durable Surface state worth preserving across an interior bed save:
/// a wounded, credited Nemi; a dead innkeeper; a restock-due merchant;
/// hostile guards; a dead consequential worm with loot; a dead Relay
/// disposable with loot; and a loose Surface pickup.
fn stage_surface_state(world: &mut World) -> SurfaceStaging {
    let placements = world.resource::<Placements>().clone();
    let disposable_in = |area: Area| {
        placements
            .encounters()
            .find(|entry| entry.area == area && entry.class().is_disposable())
            .map(|entry| EncounterId::Added(entry.id))
            .expect("staged disposable encounter exists")
    };
    let relay_victim = disposable_in(Area::OldRelay);
    let surface_disposable = disposable_in(Area::Surface);
    let renewing_pickup = placements
        .renewing_pickups(Area::Surface)
        .next()
        .expect("a renewing Surface pickup")
        .id;
    world.resource_mut::<OutpostSecurity>().hostile = true;
    world.resource_mut::<ShopUnlocks>().tovan = true;
    world.actor_data_mut::<Scrip>().0 = 42;
    let mut experience = *world.actor_data::<Experience>();
    let mut progress = *world.actor_data::<CharacterProgress>();
    let _ = experience.gain(500, &mut progress);
    *world.actor_data_mut::<Experience>() = experience;
    *world.actor_data_mut::<CharacterProgress>() = progress;
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Scrap, 2, test_items())
    );
    *world.actor_data_mut::<Meal>() = Meal::eaten(crate::food::MealEffects {
        health: Some(crate::food::PoolBonus::Fortify(5)),
        stamina: None,
        uumma: None,
    });
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(world)
        .expect("fixture Nemi");
    world.entity_mut(nemi).insert(NpcId::Nemi);
    world
        .get_mut::<Transform>(nemi)
        .expect("Nemi pose")
        .translation = Vec3::new(1.0, 2.0, 3.0);
    world
        .get_mut::<Health>(nemi)
        .expect("Nemi health")
        .set_current(5.0);
    world
        .get_mut::<ExperienceReward>(nemi)
        .expect("Nemi reward")
        .player_contributed = true;
    let innkeeper = world
        .spawn((
            NpcId::Innkeeper,
            Transform::from_xyz(4.0, 5.0, 6.0),
            Health::new(10.0),
            FleeState::civilian(),
        ))
        .id();
    world
        .get_mut::<Health>(innkeeper)
        .expect("innkeeper health")
        .set_current(0.0);
    world.entity_mut(innkeeper).insert(Dead);
    let merchant_id = ContentId::new("tovan");
    let merchant = world
        .spawn(Merchant::new(
            merchant_id,
            BTreeMap::from([(ItemKind::Scrap, 3)]),
            77,
        ))
        .id();
    world
        .get_mut::<Merchant>(merchant)
        .expect("staged merchant")
        .apply_saved(&SavedMerchant {
            stock: BTreeMap::from([(ItemKind::Scrap, 9)]),
            purse: 5,
            restock_started_day: Some(0),
        });
    let surface_drop = world
        .spawn((
            Pickup {
                item: ItemKind::Scrap,
                quantity: 2,
            },
            PickupArea(Area::Surface),
            Transform::from_xyz(7.0, 8.0, 9.0),
        ))
        .id();
    let guard = guard_entity(world, GuardPost::West);
    world
        .get_mut::<Health>(guard)
        .expect("guard health")
        .set_current(1.0);
    world
        .get_mut::<ExperienceReward>(guard)
        .expect("guard reward")
        .player_contributed = true;
    let worm = find_encounter(world, EncounterId::Added(ContentId::new("near_trail_worm")));
    stage_dead(
        world,
        worm,
        Area::Surface,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 3,
        }],
    );
    let relay = find_encounter(world, relay_victim);
    stage_dead(
        world,
        relay,
        Area::OldRelay,
        vec![Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        }],
    );
    SurfaceStaging {
        nemi,
        innkeeper,
        merchant,
        surface_drop,
        relay_victim,
        surface_disposable,
        renewing_pickup,
        merchant_id,
        experience,
        level: progress.level,
    }
}

struct InteriorBedFixture {
    world: World,
    tent_bed: Entity,
    interior_bed: Entity,
    player: Entity,
    resident_worm: Entity,
    staging: SurfaceStaging,
}

/// A WormNest-resident world whose Surface and Old Relay exist only as
/// absent live records, with the clock one sleep short of Surface
/// renewal and merchant restock.
fn interior_bed_world(path: PathBuf) -> InteriorBedFixture {
    let (mut world, tent_bed, player, _) =
        bed_world_with_placements(path, crate::content::test_consequential_placements());
    let staging = stage_surface_state(&mut world);
    capture_area_records(&mut world, Area::Surface);
    capture_area_records(&mut world, Area::OldRelay);
    despawn_area(&mut world, Area::Surface);
    despawn_area(&mut world, Area::OldRelay);
    for entity in [
        staging.nemi,
        staging.innkeeper,
        staging.merchant,
        staging.surface_drop,
    ] {
        world.despawn(entity);
    }
    // The absent record, not the resident resource, is authoritative
    // for guard hostility while the Surface is absent.
    world.resource_mut::<OutpostSecurity>().hostile = false;
    world
        .get_mut::<Player>(player)
        .expect("fixture player")
        .area = Area::WormNest;
    world
        .get_mut::<Health>(player)
        .expect("player health")
        .set_current(1.0);
    world.actor_data_mut::<LastDiscovery>().0 = Some(ContentId::new("hushcap_caverns"));
    let resident_worm = find_encounter(
        &mut world,
        EncounterId::Added(ContentId::new("worm_nest_vestibule_west_worm")),
    );
    world
        .get_mut::<Health>(resident_worm)
        .expect("resident worm health")
        .set_current(1.0);
    let broodmother = find_encounter(
        &mut world,
        EncounterId::Added(crate::broodmother::ENCOUNTER_ID),
    );
    stage_dead(
        &mut world,
        broodmother,
        Area::WormNest,
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 2,
        }],
    );
    world.spawn((
        Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        },
        PickupArea(Area::WormNest),
        Transform::from_xyz(-101.0, -11.0, -75.0),
    ));
    let interior_bed = world.spawn(CheckpointBed(TEST_WORM_NEST_BED)).id();
    world
        .resource_mut::<CollectedPickups>()
        .0
        .insert(staging.renewing_pickup);
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = RESTOCK_DAYS - 1;
        clock.surface_last_kill = Some(0);
        clock.relay_last_kill = Some(RESTOCK_DAYS - 2);
        clock.worm_nest_last_kill = Some(RESTOCK_DAYS - 1);
    }
    InteriorBedFixture {
        world,
        tent_bed,
        interior_bed,
        player,
        resident_worm,
        staging,
    }
}

#[test]
fn interior_bed_save_captures_resident_and_absent_world_state() {
    let dir = TestDirectory::new();
    let mut fixture = interior_bed_world(dir.path());
    let world = &mut fixture.world;

    interact_with(world, fixture.interior_bed);

    assert_eq!(world.resource::<SaveNotice>().text, Some("Game saved."));
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, RESTOCK_DAYS);
    assert_eq!(clock.surface_last_kill, None);
    assert_eq!(clock.relay_last_kill, Some(RESTOCK_DAYS - 2));
    assert!(
        world
            .get::<Health>(fixture.resident_worm)
            .expect("resident worm health")
            .is_full(),
        "sleep healed the resident interior actor"
    );
    assert!(
        world
            .get::<Health>(fixture.player)
            .expect("player health")
            .is_full()
    );
    assert!(!world.actor_data::<Meal>().has_eaten());
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("interior checkpoint")
        .clone();
    assert_eq!(checkpoint.checkpoint_bed, TEST_WORM_NEST_BED);
    assert_eq!(checkpoint.world.day, RESTOCK_DAYS);
    assert!(checkpoint.world.guards_hostile, "absent record hostility");
    assert!(checkpoint.world.tovan_shop_unlocked);
    assert_eq!(checkpoint.scrip.0, 42);
    assert!(checkpoint.inventory.count(ItemKind::Scrap) >= 2);
    assert_eq!(checkpoint.player_experience(), fixture.staging.experience);
    assert_eq!(checkpoint.progression.level(), fixture.staging.level);
    assert_eq!(checkpoint.meal, Meal::default());
    assert!(
        !checkpoint
            .collected_pickups
            .contains(&fixture.staging.renewing_pickup)
    );
    let nemi = checkpoint.npcs.get(&NpcId::Nemi).expect("absent Nemi");
    assert!(!nemi.actor.dead);
    assert_eq!(nemi.actor.position, [1.0, 2.0, 3.0]);
    assert!(
        checkpoint
            .npcs
            .get(&NpcId::Innkeeper)
            .expect("absent innkeeper")
            .actor
            .dead
    );
    assert!(
        checkpoint
            .experience
            .npc_contributions
            .contains(&NpcId::Nemi)
    );
    let guard_id = EncounterId::Guard(GuardPost::West);
    assert!(
        checkpoint
            .experience
            .encounter_contributions
            .contains(&guard_id),
        "absent guard contribution survives"
    );
    assert!(
        !checkpoint
            .encounters
            .get(&guard_id)
            .expect("absent guard")
            .actor
            .dead
    );
    let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    assert!(checkpoint.encounters[&worm_id].actor.dead);
    assert_eq!(
        checkpoint.corpse_loot[&worm_id],
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 3,
        }]
    );
    assert!(
        !checkpoint
            .encounters
            .contains_key(&fixture.staging.surface_disposable),
        "due disposable Surface records are omitted"
    );
    assert!(
        checkpoint.encounters[&fixture.staging.relay_victim]
            .actor
            .dead
    );
    assert!(
        !checkpoint
            .corpse_loot
            .contains_key(&fixture.staging.relay_victim)
    );
    let broodmother_id = EncounterId::Added(crate::broodmother::ENCOUNTER_ID);
    assert!(checkpoint.encounters[&broodmother_id].actor.dead);
    assert_eq!(
        checkpoint.corpse_loot[&broodmother_id],
        vec![Pickup {
            item: ItemKind::WormMeat,
            quantity: 2,
        }]
    );
    let surface_drop = SavedPickup {
        stack: Pickup {
            item: ItemKind::Scrap,
            quantity: 2,
        },
        area: Area::Surface,
        position: [7.0, 8.0, 9.0],
    };
    let nest_drop = SavedPickup {
        stack: Pickup {
            item: ItemKind::Scrap,
            quantity: 1,
        },
        area: Area::WormNest,
        position: [-101.0, -11.0, -75.0],
    };
    assert_eq!(checkpoint.pickups.len(), 2, "no duplicated loose stacks");
    assert!(checkpoint.pickups.contains(&surface_drop));
    assert!(checkpoint.pickups.contains(&nest_drop));
    let merchant = checkpoint
        .merchant(fixture.staging.merchant_id)
        .expect("absent merchant");
    assert_eq!(merchant.stock.get(&ItemKind::Scrap), Some(&3));
    assert_eq!(merchant.purse, 77);
    assert_eq!(merchant.restock_started_day, None);
    let loaded = read_save(&dir.path()).expect("disk checkpoint reloads");
    assert_eq!(loaded.checkpoint_bed, TEST_WORM_NEST_BED);
    assert_eq!(loaded.world.day, RESTOCK_DAYS);
}

#[test]
fn interior_plain_sleep_turns_over_absent_records_without_checkpoint_or_files() {
    let dir = TestDirectory::new();
    let mut fixture = interior_bed_world(dir.path());
    let world = &mut fixture.world;
    let mut renewals = world.resource::<Messages<RenewArea>>().get_cursor_current();

    world.write_message(SleepWithoutSaving(fixture.interior_bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("interior plain sleep system");

    assert_eq!(
        world.resource::<SaveNotice>().text,
        Some("A new day dawns.")
    );
    let clock = world.resource::<RespawnClock>();
    assert_eq!(clock.day, RESTOCK_DAYS);
    assert_eq!(clock.surface_last_kill, None);
    assert_eq!(clock.relay_last_kill, Some(RESTOCK_DAYS - 2));
    assert_eq!(
        renewals
            .read(world.resource::<Messages<RenewArea>>())
            .count(),
        0,
        "absent areas renew through their records, not RenewArea"
    );
    assert!(
        world
            .get::<Health>(fixture.resident_worm)
            .expect("resident worm health")
            .is_full()
    );
    assert!(
        world
            .get::<Health>(fixture.player)
            .expect("player health")
            .is_full()
    );
    assert!(!world.actor_data::<Meal>().has_eaten());
    assert_eq!(world.actor_data::<LastDiscovery>().0, None);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        fs::read_dir(&dir.0).expect("save directory").count(),
        0,
        "plain sleep writes no save file"
    );
    let records = world.resource::<LiveAreaRecords>();
    let surface = records.state(Area::Surface);
    let guard = surface
        .encounters
        .get(&EncounterId::Guard(GuardPost::West))
        .expect("absent guard record");
    assert_eq!(guard.actor.health, guard.actor.maximum, "absent heal");
    let nemi = surface.npcs.get(&NpcId::Nemi).expect("absent Nemi record");
    assert_eq!(nemi.actor.health, nemi.actor.maximum, "absent Nemi heal");
    assert!(
        surface
            .npcs
            .get(&NpcId::Innkeeper)
            .expect("absent innkeeper record")
            .actor
            .dead
    );
    let worm_id = EncounterId::Added(ContentId::new("near_trail_worm"));
    let worm = surface
        .encounters
        .get(&worm_id)
        .expect("consequential record");
    assert!(worm.actor.dead);
    assert_eq!(worm.corpse_loot.len(), 1, "consequential loot is kept");
    assert!(
        !surface
            .encounters
            .contains_key(&fixture.staging.surface_disposable),
        "due disposable records drop"
    );
    let relay = records
        .state(Area::OldRelay)
        .encounters
        .get(&fixture.staging.relay_victim)
        .expect("non-due Relay record kept");
    assert!(relay.actor.dead);
    assert!(relay.corpse_loot.is_empty(), "disposable loot swept");
    let merchant = surface
        .merchants
        .get(&fixture.staging.merchant_id)
        .expect("absent merchant record");
    assert_eq!(merchant.stock_of(ItemKind::Scrap), 3, "absent restock");
    assert_eq!(merchant.purse(), 77);
    assert_eq!(merchant.restock_started_day(), None);
    assert!(
        !world
            .resource::<CollectedPickups>()
            .0
            .contains(&fixture.staging.renewing_pickup),
        "renewing absent pickups are forgotten"
    );
}

#[test]
fn failed_interior_save_leaves_live_records_checkpoint_and_files_unchanged() {
    let dir = TestDirectory::new();
    let mut fixture = interior_bed_world(dir.path());
    let world = &mut fixture.world;
    world.insert_resource(SaveSlot::open(None));

    interact_with(world, fixture.interior_bed);

    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, RESTOCK_DAYS - 1);
    assert_eq!(
        world
            .get::<Health>(fixture.resident_worm)
            .expect("resident worm health")
            .current(),
        1.0
    );
    assert_eq!(
        world
            .get::<Health>(fixture.player)
            .expect("player health")
            .current(),
        1.0
    );
    assert!(world.actor_data::<Meal>().has_eaten());
    assert!(
        !world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::RestedAtBed)
    );
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    assert_eq!(fs::read_dir(&dir.0).expect("save directory").count(), 0);
    let records = world.resource::<LiveAreaRecords>();
    let surface = records.state(Area::Surface);
    let guard = surface
        .encounters
        .get(&EncounterId::Guard(GuardPost::West))
        .expect("absent guard record");
    assert_eq!(guard.actor.health, 1.0, "absent record not healed");
    let merchant = surface
        .merchants
        .get(&fixture.staging.merchant_id)
        .expect("absent merchant record");
    assert_eq!(
        merchant.stock_of(ItemKind::Scrap),
        9,
        "no restock on failure"
    );
    assert_eq!(merchant.purse(), 5);
    let relay = records
        .state(Area::OldRelay)
        .encounters
        .get(&fixture.staging.relay_victim)
        .expect("Relay record kept");
    assert_eq!(relay.corpse_loot.len(), 1, "loot not swept on failure");
    assert!(
        surface
            .encounters
            .contains_key(&fixture.staging.surface_disposable)
    );

    // Live state survived the failure, so a working slot saves cleanly.
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));
    interact_with(world, fixture.interior_bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Game saved."));
    assert_eq!(world.resource::<RespawnClock>().day, RESTOCK_DAYS);
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("retry checkpoint")
            .checkpoint_bed,
        TEST_WORM_NEST_BED
    );
}

#[test]
fn bed_save_without_any_nemi_record_shows_the_failure_notice() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("fixture Nemi");
    world.despawn(nemi);
    world
        .get_mut::<Health>(player)
        .expect("player health")
        .set_current(1.0);

    interact_with(&mut world, bed);

    // Neither a resident capture nor an absent record has Nemi, so
    // snapshot validation rejects the save: the player gets the
    // failure notice and live state is untouched, never a silent fade.
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, 0);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        world
            .get::<Health>(player)
            .expect("player health")
            .current(),
        1.0
    );
}

#[test]
fn mismatched_or_invalid_bed_requests_never_sleep_or_save() {
    let dir = TestDirectory::new();
    let mut fixture = interior_bed_world(dir.path());
    let (tent_bed, interior_bed, player, resident_worm) = (
        fixture.tent_bed,
        fixture.interior_bed,
        fixture.player,
        fixture.resident_worm,
    );
    let world = &mut fixture.world;
    let unknown_bed = world
        .spawn(CheckpointBed(ContentId::new("no_such_bed")))
        .id();
    let sleep_attempt = |world: &mut World, entity: Entity| {
        // Each run_system_once builds a fresh reader, so clear messages
        // from earlier attempts out of the buffer first.
        world.resource_mut::<Messages<SleepWithoutSaving>>().clear();
        world.write_message(SleepWithoutSaving(entity));
        world
            .run_system_once(sleep_without_saving)
            .expect("plain sleep attempt");
    };
    let assert_untouched = |world: &World, dir: &TestDirectory, phase: &str| {
        assert_eq!(
            world.resource::<RespawnClock>().day,
            RESTOCK_DAYS - 1,
            "day advanced during {phase}"
        );
        assert_eq!(
            world
                .get::<Health>(resident_worm)
                .expect("resident worm health")
                .current(),
            1.0
        );
        assert!(
            !world
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::RestedAtBed)
        );
        assert!(world.resource::<RunSave>().checkpoint().is_none());
        assert_eq!(world.resource::<SaveNotice>().text, None);
        assert_eq!(fs::read_dir(&dir.0).expect("save directory").count(), 0);
    };

    // A Surface checkpoint bed while the player is in the Worm Nest.
    interact_with(world, tent_bed);
    assert_untouched(world, &dir, "tent save");
    sleep_attempt(world, tent_bed);
    assert_untouched(world, &dir, "tent sleep");
    // Unknown bed identities and missing entities.
    interact_with(world, unknown_bed);
    sleep_attempt(world, unknown_bed);
    interact_with(world, Entity::PLACEHOLDER);
    sleep_attempt(world, Entity::PLACEHOLDER);
    assert_untouched(world, &dir, "unknown and placeholder");
    // The interior bed while the player is back on the Surface.
    world
        .get_mut::<Player>(player)
        .expect("fixture player")
        .area = Area::Surface;
    interact_with(world, interior_bed);
    sleep_attempt(world, interior_bed);
    assert_untouched(world, &dir, "interior bed from surface");
}
