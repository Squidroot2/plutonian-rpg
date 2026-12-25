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
    ui::{
        character_ui::{CharacterSubtab, CharacterUiPlugin},
        inventory_ui::{InventoryRow, InventoryUiPlugin, InventoryUiState},
        quest_ui::{QuestSelection, QuestSubtab, QuestUiPlugin},
        settings::SettingsMenu,
        title::TitlePlugin,
    },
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
    world.init_resource::<ExperienceNotice>();
    world.init_resource::<NextState<GameState>>();
    world.init_resource::<Messages<SaveAtBed>>();
    world.init_resource::<Messages<SleepWithoutSaving>>();
    world.init_resource::<Messages<RenewArea>>();
    world.init_resource::<RespawnClock>();

    world.insert_resource(placements.stock(test_items()).expect("starter stock"));
    world.init_resource::<WeaponRackStorage>();
    world.init_resource::<CollectedPickups>();
    world.insert_resource(placements.clone());
    world.insert_resource(crate::content::test_skills().clone());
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
    let placements = crate::content::test_consequential_placements();
    let (mut world, bed, player, _) = bed_world_with_placements(dir.path(), placements);
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("Nemi");
    let guard = guard_entity(&mut world, GuardPost::West);
    let resident = world.spawn((NpcId::Isera, Health::new(64.0))).id();
    let disposable = encounter_entity(&mut world, ContentId::new("relay_junction_worm"));
    let consequential = encounter_entity(&mut world, ContentId::new("near_trail_worm"));
    let actors = [player, nemi, guard, resident, disposable, consequential];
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
    let saved_day = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep saved")
        .world
        .day;
    assert_eq!(saved_day, 6);
    assert_eq!(
        world
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep saved")
            .world
            .surface_last_kill,
        None
    );

    // Plain sleep also heals every living actor, clears LastDiscovery,
    // emits RenewArea for due areas, and leaves the checkpoint unchanged.
    {
        let mut clock = world.resource_mut::<RespawnClock>();
        clock.day = 5;
        clock.surface_last_kill = Some(0);
        clock.relay_last_kill = Some(4);
    }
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
    world.write_message(SleepWithoutSaving::new(bed));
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
}

fn interact_with(world: &mut World, entity: Entity) {
    world.resource_mut::<Messages<SaveAtBed>>().clear();
    world.write_message(SaveAtBed::new(entity));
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
    world.write_message(SleepWithoutSaving::new(bed));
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

/// Stage a player several banked levels deep whose next rest crosses
/// exactly one level threshold, and return the staged values.
fn stage_banked_rest(world: &mut World, player: Entity) -> (Experience, CharacterProgress) {
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let level = crate::level::Level::new(3).expect("valid test level");
    let required = Experience::required(level).expect("level three has a threshold");
    let staged = (
        Experience(required - reward / 2),
        CharacterProgress {
            level,
            unspent: 6,
            // Level 3 earned one skill point and none is spent yet.
            skill_unspent: 1,
            granted_skill_points: 0,
        },
    );
    world
        .get_mut::<Experience>(player)
        .expect("player experience")
        .0 = staged.0.0;
    *world
        .get_mut::<CharacterProgress>(player)
        .expect("player progress") = staged.1;
    staged
}

/// The XP and progression this rest projects from the player's currently
/// staged values, computed independently of the commit systems.
fn projected_after_rest(world: &World, player: Entity) -> (Experience, CharacterProgress) {
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let mut experience = *world.get::<Experience>(player).expect("player experience");
    let mut progress = *world
        .get::<CharacterProgress>(player)
        .expect("player progress");
    let _ = experience.gain(reward, &mut progress);
    (experience, progress)
}

/// A joint draft for the staged rest with the given attribute increases
/// and skill purchases (skill ID, rank count pairs), built against the
/// projected balances including rest-earned points.
fn joint_draft_for(
    world: &World,
    player: Entity,
    increases: [u8; crate::attributes::AttributeId::VARIANTS.len()],
    skill_buys: &[(&str, u8)],
) -> crate::attributes::AttributeAllocationDraft {
    let (_, projected) = projected_after_rest(world, player);
    let ranks = world
        .get::<AttributeRanks>(player)
        .expect("player ranks")
        .clone();
    let starting_skills = world
        .get::<SkillRanks>(player)
        .expect("player skills")
        .clone();
    let catalog = world.resource::<Skills>();
    let mut draft = crate::attributes::AttributeAllocationDraft::new_with_skills(
        ranks,
        projected.unspent,
        starting_skills,
        projected.level,
        projected.skill_unspent,
        projected.granted_skill_points,
        catalog,
    )
    .expect("staged joint draft is valid");
    for (&id, &added) in crate::attributes::AttributeId::VARIANTS
        .iter()
        .zip(increases.iter())
    {
        for _ in 0..added {
            draft
                .increase(id)
                .expect("staged increases fit the projected balance");
        }
    }
    for &(skill, count) in skill_buys {
        for _ in 0..count {
            draft
                .buy_skill(catalog, ContentId::new(skill))
                .expect("staged skill purchases fit the projected balance");
        }
    }
    draft
}

/// A validated joint allocation for the staged rest with the given
/// attribute increases and skill purchases, confirmed together.
fn joint_allocation_for(
    world: &World,
    player: Entity,
    increases: [u8; crate::attributes::AttributeId::VARIANTS.len()],
    skill_buys: &[(&str, u8)],
) -> crate::attributes::ValidatedAllocation {
    joint_draft_for(world, player, increases, skill_buys)
        .confirm_with_skills(world.resource::<Skills>())
        .expect("staged joint allocation is valid")
}

fn rest_save_at_bed_mode(world: &mut World, bed: Entity, player: Entity, expected_xp: u64) {
    interact_with(world, bed);
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    // The projected XP committed live exactly once, not queued.
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        Some(format!("+{expected_xp} XP")),
        "the waking award notice reports the rest XP once"
    );
    let mut expected_experience = Experience::default();
    let mut expected_progress = CharacterProgress::default();
    let _ = expected_experience.gain(expected_xp, &mut expected_progress);
    assert_eq!(world.get::<Experience>(player), Some(&expected_experience));
    assert_eq!(
        world.get::<CharacterProgress>(player),
        Some(&expected_progress)
    );
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("sleep and save checkpoint")
        .clone();
    let mut restored = restore_test_journal(&checkpoint.journal);
    assert!(restored.is_complete(REST_BEFORE_THE_RELAY));
    assert_eq!(restored.take_completion_xp(), 0);
    assert!(restored.expects(QuestAction::EnteredRelay));
    assert_eq!(checkpoint.player_experience(), expected_experience);
    assert_eq!(checkpoint.progression.level(), expected_progress.level);
    assert_eq!(
        checkpoint.progression.skill_ranks(),
        SkillRanks::default(),
        "the direct night banks skill points without learning perks"
    );
    assert_eq!(
        checkpoint.progression.skill_balance(),
        expected_progress.skill_unspent
    );
    assert_eq!(
        world.get::<SkillRanks>(player),
        Some(&SkillRanks::default())
    );

    interact_with(world, bed);
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.get::<Experience>(player),
        Some(&expected_experience),
        "a repeated bed save must not award the rest XP again"
    );
}

fn rest_plain_sleep_mode(world: &mut World, bed: Entity, player: Entity, expected_xp: u64) {
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving system");
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        Some(format!("+{expected_xp} XP")),
        "the waking award notice reports the rest XP once"
    );
    assert_eq!(
        world.get::<Experience>(player),
        Some(&Experience(expected_xp)),
        "plain sleep commits the projected XP live exactly once"
    );
    assert_eq!(
        world.get::<SkillRanks>(player),
        Some(&SkillRanks::default()),
        "the direct night banks skill points without learning perks"
    );
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    let fresh = test_journal();
    assert_eq!(fresh.status(REST_BEFORE_THE_RELAY), None);
    assert!(!fresh.beacon_powered());
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("repeated sleep without saving system");
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.get::<Experience>(player),
        Some(&Experience(expected_xp))
    );
}

fn rest_save_with_allocation_mode(world: &mut World, bed: Entity, player: Entity) {
    let _staged = stage_banked_rest(world, player);
    let (expected_experience, projected) = projected_after_rest(world, player);
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let starting_ranks = world
        .get::<AttributeRanks>(player)
        .expect("player ranks")
        .clone();
    world
        .get_mut::<Health>(player)
        .expect("player health")
        .set_current(1.0);
    // Partial spending on both budgets: Vitality +2 and Focus +1 of the
    // projected attribute balance plus one skill rank, banking both
    // remainders.
    let allocation = joint_allocation_for(world, player, [2, 0, 0, 0, 0, 1, 0], &[("footwork", 1)]);
    let remaining = projected.unspent - allocation.spent_points();
    world.write_message(SaveAtBed {
        bed,
        allocation: Some(allocation.clone()),
    });
    world.run_system_once(save_at_bed).expect("bed save system");

    assert_eq!(
        world.resource::<RespawnClock>().day,
        1,
        "the allocation night must advance the day once"
    );
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        Some(format!("+{reward} XP"))
    );
    assert_eq!(
        world.get::<AttributeRanks>(player),
        Some(allocation.ranks()),
        "live ranks must be the confirmed ranks"
    );
    assert_eq!(
        world.get::<SkillRanks>(player),
        Some(allocation.skills()),
        "live skill ranks must be the confirmed ranks"
    );
    assert_eq!(
        world.get::<crate::skills::SkillModifiers>(player),
        Some(
            &crate::skills::SkillModifiers::derive(
                world.resource::<Skills>(),
                allocation.skills(),
            )
            .expect("confirmed skills derive modifiers")
        ),
        "live skill modifiers must derive from the confirmed ranks"
    );
    assert_eq!(world.get::<Experience>(player), Some(&expected_experience));
    assert_eq!(
        world.get::<CharacterProgress>(player),
        Some(&CharacterProgress {
            level: projected.level,
            unspent: remaining,
            skill_unspent: allocation.remaining_skill_points(),
            granted_skill_points: projected.granted_skill_points,
        })
    );
    let health = world.get::<Health>(player).expect("player health");
    assert_eq!(
        (health.current(), health.maximum()),
        (
            allocation.ranks().effects().health,
            allocation.ranks().effects().health
        ),
        "morning health restores at the confirmed Vitality maximum"
    );
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("allocation sleep and save checkpoint")
        .clone();
    assert_eq!(checkpoint.progression.ranks(), *allocation.ranks());
    assert_eq!(checkpoint.progression.skill_ranks(), *allocation.skills());
    assert_eq!(
        checkpoint.progression.skill_balance(),
        allocation.remaining_skill_points()
    );
    assert_eq!(checkpoint.progression.level(), projected.level);
    assert_eq!(checkpoint.player_experience(), expected_experience);
    let mut restored = restore_test_journal(&checkpoint.journal);
    assert!(restored.is_complete(REST_BEFORE_THE_RELAY));
    assert_eq!(restored.take_completion_xp(), 0);
    assert_ne!(
        checkpoint
            .progression
            .ranks()
            .rank(crate::attributes::AttributeId::Vitality),
        starting_ranks.rank(crate::attributes::AttributeId::Vitality),
        "the checkpoint must capture the confirmed ranks"
    );

    // Repeating the same confirmed allocation is rejected: the
    // night, the live character, and the checkpoint stay put.
    world.write_message(SaveAtBed {
        bed,
        allocation: Some(allocation.clone()),
    });
    world
        .run_system_once(save_at_bed)
        .expect("repeated bed save system");
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, 1);
    assert_eq!(world.get::<Experience>(player), Some(&expected_experience));
    assert_eq!(
        world.get::<CharacterProgress>(player),
        Some(&CharacterProgress {
            level: projected.level,
            unspent: remaining,
            skill_unspent: allocation.remaining_skill_points(),
            granted_skill_points: projected.granted_skill_points,
        })
    );
    let checkpoint_after = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("checkpoint survives the rejected repeat");
    assert_eq!(checkpoint_after.world.day, checkpoint.world.day);
    assert_eq!(checkpoint_after.progression.ranks(), *allocation.ranks());
    assert_eq!(
        checkpoint_after.progression.skill_ranks(),
        *allocation.skills()
    );
    assert_eq!(world.get::<SkillRanks>(player), Some(allocation.skills()));
}

fn rest_plain_with_allocation_mode(world: &mut World, bed: Entity, player: Entity) {
    let _staged = stage_banked_rest(world, player);
    let (expected_experience, projected) = projected_after_rest(world, player);
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    // Full attribute spending: every projected point on Focus, plus one
    // skill rank from the separate skill balance.
    let focus_points = u8::try_from(projected.unspent).expect("projected balance fits in ranks");
    let allocation = joint_allocation_for(
        world,
        player,
        [0, 0, 0, 0, 0, focus_points, 0],
        &[("footwork", 1)],
    );
    world.write_message(SleepWithoutSaving {
        bed,
        allocation: Some(allocation.clone()),
    });
    world
        .run_system_once(sleep_without_saving)
        .expect("plain allocated sleep system");

    assert!(world.resource::<RunSave>().checkpoint().is_none());
    assert_eq!(world.resource::<RespawnClock>().day, 1);
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        Some(format!("+{reward} XP"))
    );
    assert_eq!(
        world.get::<AttributeRanks>(player),
        Some(allocation.ranks())
    );
    assert_eq!(
        world.get::<SkillRanks>(player),
        Some(allocation.skills()),
        "plain sleep must install the confirmed skill ranks live"
    );
    assert_eq!(
        world.get::<crate::skills::SkillModifiers>(player),
        Some(
            &crate::skills::SkillModifiers::derive(
                world.resource::<Skills>(),
                allocation.skills(),
            )
            .expect("confirmed skills derive modifiers")
        ),
        "live skill modifiers must derive from the confirmed ranks"
    );
    assert_eq!(world.get::<Experience>(player), Some(&expected_experience));
    assert_eq!(
        world.get::<CharacterProgress>(player),
        Some(&CharacterProgress {
            level: projected.level,
            unspent: 0,
            skill_unspent: allocation.remaining_skill_points(),
            granted_skill_points: projected.granted_skill_points,
        }),
        "full attribute spending banks no attribute points"
    );
    let uumma = world
        .get::<crate::combat::Uumma>(player)
        .expect("player uumma");
    assert_eq!(
        uumma.maximum(),
        allocation.ranks().effects().uumma,
        "morning Uumma derives from the confirmed Focus rank"
    );

    // Repeating the same confirmed allocation changes nothing.
    let confirmed_skills = allocation.skills().clone();
    let remaining_skill_points = allocation.remaining_skill_points();
    world.write_message(SleepWithoutSaving {
        bed,
        allocation: Some(allocation),
    });
    world
        .run_system_once(sleep_without_saving)
        .expect("repeated plain allocated sleep system");
    assert_eq!(world.resource::<RespawnClock>().day, 1);
    assert_eq!(world.get::<Experience>(player), Some(&expected_experience));
    assert_eq!(
        world.get::<CharacterProgress>(player),
        Some(&CharacterProgress {
            level: projected.level,
            unspent: 0,
            skill_unspent: remaining_skill_points,
            granted_skill_points: projected.granted_skill_points,
        })
    );
    assert_eq!(world.get::<SkillRanks>(player), Some(&confirmed_skills));
}

fn rest_failed_allocation_mode(
    world: &mut World,
    bed: Entity,
    player: Entity,
    nemi: Entity,
    dir: &TestDirectory,
) {
    let staged = stage_banked_rest(world, player);
    let (expected_experience, projected) = projected_after_rest(world, player);
    let starting_ranks = world
        .get::<AttributeRanks>(player)
        .expect("player ranks")
        .clone();
    let starting_skills = world
        .get::<SkillRanks>(player)
        .expect("player skills")
        .clone();
    // Deferred attribute spending with one skill rank spent: attributes
    // bank in full, and the skill rank commits only on the successful
    // retry.
    let allocation = joint_allocation_for(world, player, [0; 7], &[("footwork", 1)]);
    for actor in [player, nemi] {
        world
            .get_mut::<Health>(actor)
            .expect("actor health")
            .set_current(1.0);
    }
    world.insert_resource(SaveSlot::open(None));
    world.write_message(SaveAtBed {
        bed,
        allocation: Some(allocation.clone()),
    });
    world
        .run_system_once(save_at_bed)
        .expect("failed bed save system");
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, 0);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    for actor in [player, nemi] {
        assert_eq!(
            world.get::<Health>(actor).expect("actor health").current(),
            1.0,
            "a failed write must not apply morning effects"
        );
    }
    assert_eq!(
        world
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active),
        "a failed write leaves the rest quest available"
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        None,
        "a failed write shows no award notice"
    );
    assert_eq!(world.get::<AttributeRanks>(player), Some(&starting_ranks));
    assert_eq!(world.get::<SkillRanks>(player), Some(&starting_skills));
    assert_eq!(world.get::<Experience>(player), Some(&staged.0));
    assert_eq!(world.get::<CharacterProgress>(player), Some(&staged.1));

    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));
    let confirmed_skills = allocation.skills().clone();
    let remaining_skill_points = allocation.remaining_skill_points();
    world.write_message(SaveAtBed {
        bed,
        allocation: Some(allocation),
    });
    world
        .run_system_once(save_at_bed)
        .expect("retry bed save system");
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        Some(format!(
            "+{} XP",
            world
                .resource::<QuestJournal>()
                .completion_reward(REST_BEFORE_THE_RELAY)
                .expect("rest quest reward")
        )),
        "the successful retry shows the award notice once"
    );
    assert_eq!(world.resource::<RespawnClock>().day, 1);
    assert_eq!(world.get::<AttributeRanks>(player), Some(&starting_ranks));
    assert_eq!(
        world.get::<SkillRanks>(player),
        Some(&confirmed_skills),
        "the successful retry installs the confirmed skill ranks once"
    );
    assert_eq!(world.get::<Experience>(player), Some(&expected_experience));
    assert_eq!(
        world.get::<CharacterProgress>(player),
        Some(&CharacterProgress {
            skill_unspent: remaining_skill_points,
            ..projected
        }),
        "deferred attribute spending banks the whole projected attribute balance"
    );
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("retry bed save checkpoint");
    assert!(restore_test_journal(&checkpoint.journal).is_complete(REST_BEFORE_THE_RELAY));
    assert_eq!(checkpoint.progression.ranks(), starting_ranks);
    assert_eq!(checkpoint.progression.skill_ranks(), confirmed_skills);
    assert_eq!(checkpoint.player_experience(), expected_experience);
}

fn rest_plain_skill_only_mode(world: &mut World, bed: Entity, player: Entity) {
    let _staged = stage_banked_rest(world, player);
    let (expected_experience, projected) = projected_after_rest(world, player);
    let reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    let starting_ranks = world
        .get::<AttributeRanks>(player)
        .expect("player ranks")
        .clone();
    world
        .get_mut::<Health>(player)
        .expect("player health")
        .set_current(1.0);
    // Skill-only spending: no attribute increases, two skill ranks, and
    // every projected point banked for a later bed.
    let allocation = joint_allocation_for(world, player, [0; 7], &[("footwork", 2)]);
    joint_night(world, bed, false, Some(allocation.clone()));
    assert_eq!(world.resource::<RespawnClock>().day, 1);
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(REST_BEFORE_THE_RELAY)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(
        world.resource::<ExperienceNotice>().text,
        Some(format!("+{reward} XP"))
    );
    assert_joint_morning(
        world,
        player,
        &starting_ranks,
        allocation.skills(),
        CharacterProgress {
            skill_unspent: allocation.remaining_skill_points(),
            ..projected
        },
        expected_experience,
    );
    assert_eq!(
        projected
            .skill_unspent
            .saturating_sub(allocation.spent_skill_points()),
        allocation.remaining_skill_points(),
        "rest-earned skill points must be available that night"
    );
    assert!(world.resource::<RunSave>().checkpoint().is_none());

    // Repeating the skill-only allocation is rejected.
    joint_night(world, bed, false, Some(allocation.clone()));
    assert_eq!(world.resource::<RespawnClock>().day, 1);
    assert_joint_morning(
        world,
        player,
        &starting_ranks,
        allocation.skills(),
        CharacterProgress {
            skill_unspent: allocation.remaining_skill_points(),
            ..projected
        },
        expected_experience,
    );
}

fn rest_invalidated_joint_mode(world: &mut World, bed: Entity, player: Entity) {
    let staged = stage_banked_rest(world, player);
    let starting_ranks = world
        .get::<AttributeRanks>(player)
        .expect("player ranks")
        .clone();
    let starting_skills = world
        .get::<SkillRanks>(player)
        .expect("player skills")
        .clone();
    let allocation = joint_allocation_for(world, player, [0, 0, 0, 0, 0, 1, 0], &[("footwork", 1)]);
    // Live ranks move after the allocation was confirmed, so it no
    // longer validates: the whole night, skills included, is rejected.
    let mutated = starting_ranks.clone().with_rank(
        crate::attributes::AttributeId::Vitality,
        starting_ranks.rank(crate::attributes::AttributeId::Vitality) + 1,
    );
    *world
        .get_mut::<AttributeRanks>(player)
        .expect("player ranks") = mutated.clone();
    joint_night(world, bed, false, Some(allocation));
    assert_eq!(world.resource::<RespawnClock>().day, 0);
    assert_eq!(world.get::<AttributeRanks>(player), Some(&mutated));
    assert_eq!(world.get::<SkillRanks>(player), Some(&starting_skills));
    assert_eq!(world.get::<Experience>(player), Some(&staged.0));
    assert_eq!(world.get::<CharacterProgress>(player), Some(&staged.1));
    assert_eq!(
        world
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(world.resource::<ExperienceNotice>().text, None);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
}

fn rest_refused_inn_bed_mode(world: &mut World, player: Entity) {
    let inn_bed = world.spawn(CheckpointBed(CROSSING_INN_BED)).id();
    let staged = stage_banked_rest(world, player);
    let starting_ranks = world
        .get::<AttributeRanks>(player)
        .expect("player ranks")
        .clone();
    let starting_skills = world
        .get::<SkillRanks>(player)
        .expect("player skills")
        .clone();
    let allocation = joint_allocation_for(world, player, [1, 0, 0, 0, 0, 0, 0], &[("footwork", 1)]);
    for save in [true, false] {
        joint_night(world, inn_bed, save, Some(allocation.clone()));
        assert_eq!(world.resource::<RespawnClock>().day, 0);
        assert_eq!(world.get::<AttributeRanks>(player), Some(&starting_ranks));
        assert_eq!(world.get::<SkillRanks>(player), Some(&starting_skills));
        assert_eq!(world.get::<Experience>(player), Some(&staged.0));
        assert_eq!(world.get::<CharacterProgress>(player), Some(&staged.1));
        assert_eq!(
            world
                .resource::<QuestJournal>()
                .status(REST_BEFORE_THE_RELAY),
            Some(QuestStatus::Active)
        );
        assert!(world.resource::<RunSave>().checkpoint().is_none());
    }
}

#[test]
fn rest_before_the_relay_follows_bed_sleep_and_failure_paths() {
    enum Mode {
        SaveAtBed,
        PlainSleep,
        SaveWithAllocation,
        PlainWithAllocation,
        FailedAllocationThenRetry,
        PlainSkillOnly,
        InvalidatedJoint,
        RefusedInnBed,
    }
    for mode in [
        Mode::SaveAtBed,
        Mode::PlainSleep,
        Mode::SaveWithAllocation,
        Mode::PlainWithAllocation,
        Mode::FailedAllocationThenRetry,
        Mode::PlainSkillOnly,
        Mode::InvalidatedJoint,
        Mode::RefusedInnBed,
    ] {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        let nemi = world
            .query_filtered::<Entity, With<Nemi>>()
            .single(&world)
            .expect("Nemi");
        let expected_xp = world
            .resource::<QuestJournal>()
            .completion_reward(REST_BEFORE_THE_RELAY)
            .expect("rest quest reward");
        complete_last_light(&mut world);

        match mode {
            Mode::SaveAtBed => rest_save_at_bed_mode(&mut world, bed, player, expected_xp),
            Mode::PlainSleep => rest_plain_sleep_mode(&mut world, bed, player, expected_xp),
            Mode::SaveWithAllocation => rest_save_with_allocation_mode(&mut world, bed, player),
            Mode::PlainWithAllocation => rest_plain_with_allocation_mode(&mut world, bed, player),
            Mode::FailedAllocationThenRetry => {
                rest_failed_allocation_mode(&mut world, bed, player, nemi, &dir)
            }
            Mode::PlainSkillOnly => rest_plain_skill_only_mode(&mut world, bed, player),
            Mode::InvalidatedJoint => rest_invalidated_joint_mode(&mut world, bed, player),
            Mode::RefusedInnBed => rest_refused_inn_bed_mode(&mut world, player),
        }
    }
}

/// Assert the live morning a joint night installs: both confirmed rank
/// sets, their derived effects, and the projected XP and banked remains.
fn assert_joint_morning(
    world: &World,
    player: Entity,
    expected_ranks: &AttributeRanks,
    expected_skills: &SkillRanks,
    expected_progress: CharacterProgress,
    expected_experience: Experience,
) {
    assert_eq!(world.get::<AttributeRanks>(player), Some(expected_ranks));
    assert_eq!(world.get::<SkillRanks>(player), Some(expected_skills));
    assert_eq!(
        world.get::<CharacterProgress>(player),
        Some(&expected_progress)
    );
    assert_eq!(world.get::<Experience>(player), Some(&expected_experience));
    let expected_modifiers =
        crate::skills::SkillModifiers::derive(world.resource::<Skills>(), expected_skills)
            .expect("expected skills derive modifiers");
    assert_eq!(
        world.get::<crate::skills::SkillModifiers>(player),
        Some(&expected_modifiers),
        "live skill modifiers must derive from the confirmed ranks"
    );
    let health = world.get::<Health>(player).expect("player health");
    assert_eq!(
        (health.current(), health.maximum()),
        (
            expected_ranks.effects().health,
            expected_ranks.effects().health
        ),
        "morning health restores at the confirmed Vitality maximum"
    );
}

/// Send one bed request for `bed` through the matching commit system.
fn joint_night(
    world: &mut World,
    bed: Entity,
    save: bool,
    allocation: Option<crate::attributes::ValidatedAllocation>,
) {
    if save {
        world.write_message(SaveAtBed { bed, allocation });
        world.run_system_once(save_at_bed).expect("bed save system");
    } else {
        world.write_message(SleepWithoutSaving { bed, allocation });
        world
            .run_system_once(sleep_without_saving)
            .expect("plain sleep system");
    }
}

#[test]
fn corpse_loot_validation_distinguishes_structural_errors_from_pruned_records() {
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
    let unknown = EncounterId::Added(ContentId::new("no_such_fight"));
    let live_disposable = EncounterId::Added(ContentId::new("far_trail_worm"));
    let dead_disposable = EncounterId::Added(ContentId::new("near_trail_worm"));
    let scrap = vec![Pickup {
        item: ItemKind::Scrap,
        quantity: 1,
    }];
    let worm_meat = vec![Pickup {
        item: ItemKind::WormMeat,
        quantity: 1,
    }];

    for (key, stacks) in [
        (unknown, scrap.clone()),
        (live_disposable, scrap.clone()),
        (
            guard,
            vec![Pickup {
                item: ItemKind::Scrap,
                quantity: 0,
            }],
        ),
        (
            guard,
            vec![Pickup {
                item: ItemKind::BeaconCore,
                quantity: 1,
            }],
        ),
        (guard, Vec::new()),
    ] {
        let mut invalid = base.clone();
        invalid.corpse_loot.insert(key, stacks);
        assert!(
            !invalid.is_valid(),
            "expected structural failure for {key:?}"
        );
    }

    // Structural decoding cannot see the placement catalog, so an authored
    // dead encounter's loot is well-formed until catalog-aware loading prunes it.
    let mut snapshot = base;
    snapshot.corpse_loot.insert(dead_disposable, worm_meat);
    snapshot
        .experience
        .encounter_contributions
        .insert(live_disposable);
    assert!(
        snapshot.is_valid(),
        "structural decoding accepts catalog-disposable records"
    );
    let error = validate_fixture_placements(&snapshot, crate::content::test_placements())
        .expect_err("the authoring tool rejects disposable persistence");
    assert!(error.to_string().contains("non-consequential"));

    // Catalog-aware loading prunes disposable, unknown, and live corpse loot
    // while keeping consequential corpses intact.
    snapshot.corpse_loot.insert(unknown, scrap.clone());
    snapshot.corpse_loot.insert(live_disposable, scrap);
    snapshot
        .apply_catalogs(
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
            crate::content::test_skills(),
        )
        .expect("loading prunes invalid corpse records");
    for pruned in [unknown, live_disposable, dead_disposable] {
        assert!(!snapshot.corpse_loot.contains_key(&pruned));
    }
    assert!(
        !snapshot
            .experience
            .encounter_contributions
            .contains(&live_disposable)
    );
    assert!(snapshot.corpse_loot.contains_key(&guard));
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
    assert_eq!(slot.entries[0].day, None);
    let mut run = RunSave::default();
    assert!(
        !slot.load_into(
            0,
            &mut run,
            test_items(),
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
            crate::content::test_skills(),
        ),
        "unknown checkpoint bed cannot be loaded through the slot"
    );
    assert!(
        run.checkpoint().is_none(),
        "no fallback checkpoint is loaded"
    );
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
    let error = crate::save::read_document(&file).expect_err("invalid snapshot rejected");
    assert!(error.to_string().contains("Invalid save contents"));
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
    // Each entry retains its own file's saved morning: the first bed save
    // woke on the next day, and the second save woke the day after that.
    assert_eq!(slot.entries[0].day, Some(2));
    assert_eq!(slot.entries[1].day, Some(1));
    let mut run = RunSave::default();
    assert!(slot.load_into(
        1,
        &mut run,
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
        crate::content::test_skills(),
    ));
    assert_eq!(slot.active.as_ref(), Some(&first));
    assert_eq!(
        run.checkpoint().expect("loaded save").checkpoint_bed,
        STARTING_TENT_BED
    );
    assert_eq!(run.checkpoint().expect("loaded save").world.day, 1);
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
    crate::save::read_document(&save).expect("inspect save beside settings");

    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    assert_eq!(slot.entries.len(), 1);
    assert!(slot.load_into(
        0,
        &mut RunSave::default(),
        test_items(),
        test_placements(),
        test_powers(),
        test_recipes(),
        crate::content::test_skills(),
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
    assert_eq!(
        slot.entries[bad].day, None,
        "unreadable saves retain no day"
    );
    let good = slot
        .entries
        .iter()
        .position(|entry| entry.path == valid)
        .expect("readable entry");
    assert_eq!(slot.entries[good].day, Some(1));
    let mut run = RunSave::default();
    assert!(!slot.load_into(
        bad,
        &mut run,
        test_items(),
        crate::content::test_placements(),
        crate::content::test_powers(),
        crate::content::test_recipes(),
        crate::content::test_skills(),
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
        crate::content::test_skills(),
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
            crate::content::test_skills(),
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
                crate::content::test_recipes(),
                crate::content::test_skills(),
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
            crate::content::test_skills(),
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
    let mut entries: Vec<Box<ron::value::RawValue>> =
        ron::from_str(include_str!("../../data/items/catalog.item.ron")).expect("items RON parses");
    let field_armor = entries
        .iter_mut()
        .find(|entry| entry.get_ron().contains("id: \"field_armor\""))
        .expect("field_armor exists in shipped catalog");
    let old_requirement = crate::content::test_items()[ItemKind::FieldArmor]
        .gear()
        .expect("field_armor is gear")
        .minimum_strength;
    let needle = format!("minimum_strength: {old_requirement}");
    let updated = field_armor
        .get_ron()
        .replacen(&needle, "minimum_strength: 50", 1);
    assert_ne!(updated, field_armor.get_ron(), "updated minimum_strength");
    *field_armor = ron::value::RawValue::from_ron(&updated)
        .expect("updated entry parses")
        .to_owned();
    let text = ron::ser::to_string(&entries).expect("serialize updated item catalog");
    let items: Items = ron::from_str(&text).expect("updated RON parses");
    assert_eq!(
        items[ItemKind::FieldArmor]
            .gear()
            .expect("field_armor is gear")
            .minimum_strength,
        50
    );
    saved
        .apply_catalogs(
            &items,
            crate::content::test_placements(),
            crate::content::test_powers(),
            crate::content::test_recipes(),
            crate::content::test_skills(),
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
        .set_residence(Vec3::new(8.0, 0.0, 3.0));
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
        test_recipes(),
        crate::content::test_skills(),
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
            test_recipes(),
            crate::content::test_skills(),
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
    let inspection = crate::save::read_document(&dir.path()).expect("inspect caravan");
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
    let inspection = crate::save::read_document(&dir.path()).expect("inspect auditor");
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
        crate::content::test_skills(),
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
fn failed_bed_save_leaves_state_and_files_unchanged() {
    enum Failure {
        IoError,
        NoSlot,
        MissingNemi,
    }
    for failure in [Failure::IoError, Failure::NoSlot, Failure::MissingNemi] {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let previous_file = fs::read(dir.path()).expect("first save");
        let previous_checkpoint = world.resource::<RunSave>().0.clone().expect("checkpoint");
        let previous_day = world.resource::<RespawnClock>().day;

        world
            .get_mut::<Health>(player)
            .expect("player health")
            .set_current(19.0);
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Scrap, 2, test_items())
        );

        match failure {
            Failure::IoError => {
                let bad_destination = dir.0.join("directory");
                fs::write(&bad_destination, b"block").expect("file blocks directory creation");
                world.resource_mut::<SaveSlot>().directory = Some(bad_destination);
            }
            Failure::NoSlot => {
                world.insert_resource(SaveSlot::open(None));
            }
            Failure::MissingNemi => {
                let nemi = world
                    .query_filtered::<Entity, With<Nemi>>()
                    .single(&world)
                    .expect("fixture Nemi");
                world.despawn(nemi);
            }
        }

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
    }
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
    use crate::{combat::Uumma, food::PoolBonus};

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let soup = ItemKind::parse("worm_shroom_soup").expect("shipped soup item");
    let effects = test_items()[soup]
        .food_effects()
        .expect("soup food effects");
    let ranks = AttributeRanks::default()
        .with_rank(AttributeId::Vitality, 17)
        .with_rank(AttributeId::Focus, 15);
    let base = ranks.effects();
    let meal = Meal::eaten(effects);
    let expected_health = match effects.health {
        Some(PoolBonus::Fortify(points)) => base.health + f64::from(points),
        other => panic!("expected soup to fortify health, got {other:?}"),
    };
    let expected_uumma_rate = match effects.uumma {
        Some(PoolBonus::Quicken(rate)) => base.uumma_per_second + rate,
        other => panic!("expected soup to quicken uumma, got {other:?}"),
    };

    world.entity_mut(player).insert((ranks, meal));
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(soup, 1, test_items())
    );
    interact_with(&mut world, bed);

    // Save at bed clears the active meal both live and in the checkpoint.
    let morning = read_save(&dir.path()).expect("morning checkpoint");
    assert_eq!(morning.meal, Meal::default());
    assert!(!world.actor_data::<Meal>().has_eaten());

    // Round-trip a midday snapshot carrying an active meal and verify
    // derived pools match the catalog bonuses.
    let mut midday = morning;
    midday.meal = meal;
    let midday_path = dir.0.join("midday.save");
    write_save(&midday_path, &midday).expect("write midday save");
    let loaded = read_save(&midday_path).expect("read midday save");
    assert_eq!(loaded.meal, meal);

    let mut check = World::new();
    let restored = check.spawn((
        Player::default(),
        loaded
            .progression
            .player_components(loaded.meal, crate::content::test_skills()),
    ));
    let health = restored.get::<Health>().expect("restored health");
    let uumma = restored.get::<Uumma>().expect("restored uumma");
    assert_eq!(health.maximum(), expected_health);
    assert_eq!(uumma.rate(), expected_uumma_rate);

    // Plain sleep also clears an active meal without saving.
    world.entity_mut(player).insert(meal);
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("sleep without saving clears meal");
    assert_eq!(*world.actor_data::<Meal>(), Meal::default());
}

struct SeededSleepStatuses {
    player: ActorStatuses,
    nemi: ActorStatuses,
    guard: ActorStatuses,
    meal: Meal,
}

/// Give the player, Nemi, and a guard live temporary statuses (a reserved
/// limited-use discount on the player, timed slows with admission
/// cooldowns on all three) plus an eaten meal, mirroring the statuses a
/// night must clear or preserve. Values come from the shipped catalog;
/// assertions compare snapshots, never catalog numbers.
fn seed_sleep_statuses(
    world: &mut World,
    player: Entity,
    nemi: Entity,
    guard: Entity,
) -> SeededSleepStatuses {
    let catalog = crate::content::test_statuses();
    let discount = catalog
        .get(ContentId::new("next_cast_discount"))
        .expect("shipped discount status");
    let discount_group = catalog.group(discount.group).expect("discount group");
    let slow = catalog
        .get(ContentId::new("timed_movement_slow"))
        .expect("shipped slow status");
    let slow_group = catalog.group(slow.group).expect("slow group");
    let meal = Meal::eaten(crate::food::MealEffects {
        health: Some(crate::food::PoolBonus::Fortify(5)),
        stamina: None,
        uumma: None,
    });
    world
        .entity_mut(player)
        .insert((ActorStatuses::default(), meal));
    world.entity_mut(nemi).insert(ActorStatuses::default());
    world.entity_mut(guard).insert(ActorStatuses::default());
    let key = |effect_id: ContentId, grant_id: &str, source_actor: Entity| {
        crate::statuses::StatusSourceKey {
            effect_id,
            grant_id: ContentId::new(grant_id),
            source_actor,
        }
    };
    {
        let mut statuses = world
            .get_mut::<ActorStatuses>(player)
            .expect("player statuses");
        let discount_id = statuses
            .admit(
                discount,
                discount_group,
                key(discount.id, "sleep_test_discount", player),
            )
            .expect("discount admitted");
        assert!(statuses.reserve_use(discount_id), "discount use reserved");
        statuses
            .admit(slow, slow_group, key(slow.id, "nemi_slow", nemi))
            .expect("player slow admitted");
    }
    world
        .get_mut::<ActorStatuses>(nemi)
        .expect("Nemi statuses")
        .admit(slow, slow_group, key(slow.id, "player_slow", player))
        .expect("Nemi slow admitted");
    world
        .get_mut::<ActorStatuses>(guard)
        .expect("guard statuses")
        .admit(slow, slow_group, key(slow.id, "player_slow", player))
        .expect("guard slow admitted");
    let seeded = SeededSleepStatuses {
        player: world
            .get::<ActorStatuses>(player)
            .expect("player statuses")
            .clone(),
        nemi: world
            .get::<ActorStatuses>(nemi)
            .expect("Nemi statuses")
            .clone(),
        guard: world
            .get::<ActorStatuses>(guard)
            .expect("guard statuses")
            .clone(),
        meal,
    };
    assert!(
        !seeded.player.is_empty() && !seeded.nemi.is_empty() && !seeded.guard.is_empty(),
        "seeded actors carry live statuses"
    );
    seeded
}

fn assert_sleep_statuses_preserved(
    world: &mut World,
    seeded: &SeededSleepStatuses,
    actors: (Entity, Entity, Entity),
    event_id: u64,
    phase: &str,
) {
    let (player, nemi, guard) = actors;
    for (actor, expected) in [
        (player, &seeded.player),
        (nemi, &seeded.nemi),
        (guard, &seeded.guard),
    ] {
        let statuses = world
            .get::<ActorStatuses>(actor)
            .expect("seeded actor statuses");
        assert_eq!(
            statuses.instances(),
            expected.instances(),
            "{phase} changed live status instances"
        );
        assert_eq!(
            statuses.cooldowns(),
            expected.cooldowns(),
            "{phase} changed live status cooldowns"
        );
    }
    assert_eq!(
        world.get::<Meal>(player),
        Some(&seeded.meal),
        "{phase} changed the meal"
    );
    assert!(
        !world
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(event_id))),
        "{phase} cleared the status event log"
    );
}

fn assert_sleep_statuses_cleared(world: &mut World, event_id: u64, phase: &str) {
    let mut actors = world.query::<&ActorStatuses>();
    let mut seen = 0;
    for statuses in actors.iter(world) {
        seen += 1;
        assert!(statuses.is_empty(), "{phase} left temporary statuses live");
    }
    assert!(seen >= 3, "{phase} checked no seeded actors");
    assert!(
        world
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(event_id))),
        "{phase} kept the status event log"
    );
}

/// Load a checkpoint onto freshly seeded (reused) actors: neither the
/// session reset nor actor restoration may revive temporary statuses,
/// and a learned trigger admits again immediately afterwards.
fn assert_checkpoint_restoration_starts_clean(dir: &TestDirectory, checkpoint: Snapshot) {
    let (mut fresh, _, player, _) = bed_world(dir.path());
    init_session_reset_resources(&mut fresh);
    fresh.init_resource::<crate::statuses::StatusEventLog>();
    let nemi = fresh
        .query_filtered::<Entity, With<Nemi>>()
        .single(&fresh)
        .expect("fixture Nemi");
    let guard = find_encounter(&mut fresh, EncounterId::Guard(GuardPost::West));
    seed_sleep_statuses(&mut fresh, player, nemi, guard);
    assert!(
        fresh
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(42)))
    );
    fresh.insert_resource(RunSave(Some(Arc::new(checkpoint))));
    reset_session(&mut fresh);
    assert_sleep_statuses_cleared(&mut fresh, 42, "session reset");
    seed_sleep_statuses(&mut fresh, player, nemi, guard);
    fresh
        .run_system_once(restore_actors)
        .expect("restore actors");
    assert_sleep_statuses_cleared(&mut fresh, 42, "checkpoint restoration");
    let catalog = crate::content::test_statuses();
    let slow = catalog
        .get(ContentId::new("timed_movement_slow"))
        .expect("shipped slow status");
    let slow_group = catalog.group(slow.group).expect("slow group");
    fresh
        .get_mut::<ActorStatuses>(player)
        .expect("player statuses")
        .admit(
            slow,
            slow_group,
            crate::statuses::StatusSourceKey {
                effect_id: slow.id,
                grant_id: ContentId::new("nemi_slow"),
                source_actor: nemi,
            },
        )
        .expect("slow re-admitted after restoration");
}

#[test]
fn committed_nights_clear_statuses_failed_nights_and_loads_start_clean() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.init_resource::<crate::statuses::StatusEventLog>();
    let nemi = world
        .query_filtered::<Entity, With<Nemi>>()
        .single(&world)
        .expect("fixture Nemi");
    let guard = find_encounter(&mut world, EncounterId::Guard(GuardPost::West));

    // An earlier checkpoint exists before anything goes wrong.
    interact_with(&mut world, bed);
    let earlier = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("earlier checkpoint")
        .clone();
    assert_eq!(earlier.meal, Meal::default());
    let earlier_day = world.resource::<RespawnClock>().day;

    let seeded = seed_sleep_statuses(&mut world, player, nemi, guard);
    assert!(
        world
            .resource_mut::<crate::statuses::StatusEventLog>()
            .record_if_new(Some(crate::statuses::StatusEventId(42)))
    );
    let actors = (player, nemi, guard);

    // Projection is read-only: previewing a night mutates nothing live.
    let projected = project_rest(
        world.resource::<QuestJournal>(),
        world.get::<Experience>(player).expect("player experience"),
        world
            .get::<CharacterProgress>(player)
            .expect("player progress"),
    );
    drop(projected);
    assert_sleep_statuses_preserved(&mut world, &seeded, actors, 42, "projection");

    // Failed validation: an unlearnable build never commits the night.
    let valid_skills = world
        .get::<SkillRanks>(player)
        .expect("player skills")
        .clone();
    world
        .entity_mut(player)
        .insert(SkillRanks::default().with_rank(ContentId::new("removed_perk"), 1));
    interact_with(&mut world, bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, earlier_day);
    assert_sleep_statuses_preserved(&mut world, &seeded, actors, 42, "failed validation");
    world.entity_mut(player).insert(valid_skills);

    // Failed write: no slot, no commit; retrying below must still work.
    world.insert_resource(SaveSlot::open(None));
    interact_with(&mut world, bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, earlier_day);
    assert_sleep_statuses_preserved(&mut world, &seeded, actors, 42, "failed write");
    world.insert_resource(SaveSlot::open(Some(dir.0.clone())));

    // Loading the earlier checkpoint after those failures starts clean.
    assert_checkpoint_restoration_starts_clean(&dir, earlier);

    // Successful Sleep and Save commits the same morning live and on disk.
    interact_with(&mut world, bed);
    assert_sleep_statuses_cleared(&mut world, 42, "sleep and save");
    let morning = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("morning checkpoint")
        .clone();
    assert_eq!(morning.meal, Meal::default());
    assert_eq!(
        read_save(&dir.path())
            .expect("disk morning checkpoint")
            .meal,
        Meal::default()
    );
    let retained_arc = world
        .resource::<RunSave>()
        .0
        .clone()
        .expect("morning checkpoint arc");

    // Plain Sleep clears live effects and the meal, retaining the checkpoint.
    seed_sleep_statuses(&mut world, player, nemi, guard);
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("plain sleep");
    assert_sleep_statuses_cleared(&mut world, 42, "plain sleep");
    let active = world
        .resource::<RunSave>()
        .0
        .clone()
        .expect("retained checkpoint");
    assert!(
        Arc::ptr_eq(&active, &retained_arc),
        "plain sleep replaced the checkpoint"
    );
    assert_eq!(active.world.day, morning.world.day);
    assert!(world.resource::<RespawnClock>().day > morning.world.day);

    // The morning checkpoint likewise restores no temporary effects.
    assert_checkpoint_restoration_starts_clean(&dir, morning);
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
        crate::content::test_recipes(),
        crate::content::test_skills(),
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
    let mut fixture: serde_json::Value =
        serde_json::from_str(INSPECTOR_JSON).expect("inspector fixture JSON parses");
    fixture["recipes"] = serde_json::json!(["removed_recipe"]);
    fs::write(&input, fixture.to_string()).expect("write modified fixture");
    let error = crate::save::create_from_json(&input, &output)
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
            crate::content::test_skills(),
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
            crate::content::test_skills(),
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
    let data = crate::save::read_document(&dir.path()).expect("inspect background save");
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
        skill_unspent: 4,
        granted_skill_points: 0,
    };
    let xp = Experience(41);
    world
        .entity_mut(player)
        .insert((ranks.clone(), progress, xp));
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read the saved progression");
    let restored = world.spawn((
        Player::default(),
        saved
            .progression
            .player_components(saved.meal, crate::content::test_skills()),
        saved.player_experience(),
    ));
    assert_eq!(restored.get::<AttributeRanks>(), Some(&ranks));
    assert_eq!(restored.get::<CharacterProgress>(), Some(&progress));
    assert_eq!(restored.get::<Experience>(), Some(&xp));
    let effects = ranks.effects();
    assert_eq!(
        restored.get::<Health>().expect("derived health").current(),
        effects.health
    );
    assert_eq!(
        restored.get::<Stamina>().expect("derived stamina").tuning(),
        (effects.stamina, effects.stamina_per_second)
    );
    assert_eq!(
        restored
            .get::<Stamina>()
            .expect("derived stamina")
            .fraction(),
        1.0
    );
    let pool = restored.get::<Uumma>().expect("derived uumma");
    assert_eq!(
        (pool.current(), pool.maximum()),
        (effects.uumma, effects.uumma)
    );
    assert!(
        (pool.rate() - effects.uumma_per_second).abs() < 1e-9,
        "uumma rate must match Focus effects, got {}",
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
    let inspection = crate::save::read_document(&dir.path()).expect("inspect cavern credits");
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
    for control in [Some(KeyCode::KeyS), None] {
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
            .insert_resource(crate::content::test_skills().clone())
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
            world.trigger(crate::interaction::pointer_click(load));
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
        .insert_resource(crate::content::test_skills().clone())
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
            crate::content::test_skills(),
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
    world.write_message(SleepWithoutSaving::new(bed));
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
            crate::content::test_skills(),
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

fn session_reset_app(with_ui_plugins: bool) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(test_items().clone());
    app.insert_resource(test_placements().clone());
    app.init_resource::<RunSave>();
    app.init_resource::<Messages<Hit>>();
    app.init_resource::<Messages<ConfirmedHit>>();
    app.init_resource::<Messages<ActorDefeated>>();
    if with_ui_plugins {
        app.add_plugins((InventoryUiPlugin, QuestUiPlugin, CharacterUiPlugin));
    }
    app
}

#[test]
fn session_reset_restores_ui_defaults_and_works_without_ui_plugins() {
    use crate::{inventory::InventoryKey, player_menu::MenuTab};

    for with_ui_plugins in [true, false] {
        let mut app = session_reset_app(with_ui_plugins);
        let world = app.world_mut();
        let mut menu = PlayerMenu::default();
        menu.show(MenuTab::Inventory);
        world.insert_resource(menu);
        if with_ui_plugins {
            {
                let mut ui = world.resource_mut::<InventoryUiState>();
                ui.selected = Some(InventoryRow::Bag(ItemKind::Scrap, InventoryKey(1)));
                ui.quantity = "3".into();
                ui.drop_open = true;
            }
            world.resource_mut::<QuestSelection>().0 = Some("previous-session".into());
            *world.resource_mut::<QuestSubtab>() = QuestSubtab::Completed;
            *world.resource_mut::<CharacterSubtab>() = CharacterSubtab::Skills;
            let ui = world.resource::<InventoryUiState>();
            assert_eq!(ui.selected_item(), Some(ItemKind::Scrap));
            assert!(ui.drop_is_open());
        }
        reset_session(app.world_mut());
        // No app update intervenes: the reset is complete when it returns.
        let world = app.world();
        assert!(
            !world.resource::<PlayerMenu>().is_open(),
            "gameplay menu reset directly (with_ui_plugins={with_ui_plugins})"
        );
        if with_ui_plugins {
            let ui = world.resource::<InventoryUiState>();
            assert_eq!(ui.selected_item(), None, "inventory selection carried over");
            assert!(ui.quantity.is_empty(), "inventory quantity carried over");
            assert!(!ui.drop_is_open(), "drop prompt carried over");
            assert!(!ui.popup_is_open(), "item popup carried over");
            assert_eq!(
                world.resource::<QuestSelection>().0,
                None,
                "quest selection carried over"
            );
            assert_eq!(
                *world.resource::<QuestSubtab>(),
                QuestSubtab::Active,
                "quest subtab carried over"
            );
            assert_eq!(
                *world.resource::<CharacterSubtab>(),
                CharacterSubtab::Attributes,
                "Character subtab carried over"
            );
        } else {
            assert!(world.get_resource::<InventoryUiState>().is_none());
            assert!(world.get_resource::<QuestSelection>().is_none());
            assert!(world.get_resource::<QuestSubtab>().is_none());
            assert!(world.get_resource::<CharacterSubtab>().is_none());
        }
    }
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
    world.write_message(SleepWithoutSaving::new(bed));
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
        crate::content::test_skills(),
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

fn attribute_ranks_meeting(catalog: &Skills, skills: &SkillRanks) -> AttributeRanks {
    let mut attributes = AttributeRanks::default();
    for (id, rank) in skills.iter() {
        let definition = catalog.get(id).expect("catalog skill exists");
        let checked = usize::from(rank).min(definition.max_rank());
        for rank_def in &definition.ranks[..checked] {
            for requirement in &rank_def.requirements {
                let raised = attributes
                    .rank(requirement.attribute)
                    .max(requirement.minimum);
                attributes = attributes.with_rank(requirement.attribute, raised);
            }
        }
    }
    attributes
}

fn assert_progression_json_shape(path: &Path, expected_skills: serde_json::Value) {
    let json = crate::save::read_document(path).expect("inspect skill save");
    let progression_keys: BTreeSet<&str> = json["progression"]
        .as_object()
        .expect("progression object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        progression_keys,
        BTreeSet::from(["progress", "ranks", "skills"])
    );
    let progress_keys: BTreeSet<&str> = json["progression"]["progress"]
        .as_object()
        .expect("progress object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        progress_keys,
        BTreeSet::from(["granted_skill_points", "level", "skill_unspent", "unspent"])
    );
    assert_eq!(json["progression"]["skills"], expected_skills);
}

fn reordered_skills(catalog: &Skills) -> Skills {
    let mut reordered = catalog.clone();
    reordered.centre_links.reverse();
    reordered.modifier_groups.reverse();
    reordered.skills.reverse();
    reordered.links.reverse();
    reordered
        .validate()
        .expect("reordered catalog remains valid");
    reordered
}

#[test]
fn confirmed_perk_ranks_round_trip_including_after_catalog_reordering() {
    use crate::skills::SkillModifiers;

    let catalog = crate::content::test_skills();
    let reordered = reordered_skills(catalog);
    let footwork = ContentId::new("footwork");
    let wide_sweep = ContentId::new("wide_sweep");

    // Fresh player starts with no learned ranks, zero balance, and no modifiers.
    let mut fresh_world = World::new();
    let fresh = fresh_world.spawn((
        Player::default(),
        SavedProgress::default().player_components(Meal::default(), catalog),
    ));
    assert_eq!(fresh.get::<SkillRanks>(), Some(&SkillRanks::default()));
    assert_eq!(
        fresh.get::<SkillModifiers>(),
        Some(&SkillModifiers::default())
    );
    assert_eq!(
        fresh
            .get::<CharacterProgress>()
            .expect("fresh progress")
            .skill_unspent,
        0
    );

    let partly_spent = SkillRanks::default()
        .with_rank(footwork, 1)
        .with_rank(wide_sweep, 1);
    let cases = [
        (
            partly_spent.clone(),
            serde_json::json!({"footwork": 1, "wide_sweep": 1}),
            1u32,
        ),
        (SkillRanks::default(), serde_json::json!({}), 3u32),
    ];
    for (skills, expected_json, expected_balance) in cases {
        let dir = TestDirectory::new();
        let (mut world, bed, player, _) = bed_world(dir.path());
        let progress = CharacterProgress {
            level: crate::level::Level::new(6).expect("valid test level"),
            unspent: 5,
            skill_unspent: expected_balance,
            granted_skill_points: 0,
        };
        let ranks = attribute_ranks_meeting(catalog, &skills);
        world
            .entity_mut(player)
            .insert((ranks.clone(), progress, Experience(0), skills.clone()));
        interact_with(&mut world, bed);
        let file = dir.path();
        assert_progression_json_shape(&file, expected_json);

        for candidate in [catalog, &reordered] {
            let mut slot = SaveSlot::open(Some(dir.0.clone()));
            let mut run = RunSave::default();
            assert!(slot.load_into(
                0,
                &mut run,
                test_items(),
                test_placements(),
                test_powers(),
                test_recipes(),
                candidate,
            ));
            let loaded = run.checkpoint().expect("loaded checkpoint");
            assert_eq!(loaded.progression.skill_ranks(), skills);
            assert_eq!(loaded.progression.skill_balance(), expected_balance);

            let mut check = World::new();
            let restored = check.spawn((
                Player::default(),
                loaded.progression.player_components(loaded.meal, candidate),
            ));
            let expected_modifiers =
                SkillModifiers::derive(catalog, &skills).expect("valid modifiers");
            assert_eq!(restored.get::<SkillRanks>(), Some(&skills));
            assert_eq!(restored.get::<SkillModifiers>(), Some(&expected_modifiers));
            assert_eq!(
                restored
                    .get::<CharacterProgress>()
                    .expect("restored progress")
                    .skill_unspent,
                expected_balance
            );
        }
    }
}

fn write_raw_skill_save(path: &Path, snapshot: &Snapshot, raw_id: &str, rank: u8) {
    let mut progress_json =
        serde_json::to_value(snapshot.progression.to_wire()).expect("wire progress JSON");
    progress_json["skills"] = serde_json::json!({ raw_id: rank });
    let mut wire_json =
        serde_json::to_value(content_ids::wire_snapshot(snapshot)).expect("wire JSON");
    wire_json["progression"] = progress_json;
    let wire: content_ids::WireSnapshot =
        serde_json::from_value(wire_json).expect("mutated wire snapshot");
    let defeats: BTreeSet<String> = snapshot
        .journal
        .cavern_defeats
        .iter()
        .map(|id| id.as_str().to_owned())
        .collect();
    let collected: BTreeSet<String> = snapshot
        .collected_pickups
        .iter()
        .map(|id| id.as_str().to_owned())
        .collect();
    let base = bitcode::encode(&(wire, defeats, collected));
    let npcs = content_ids::wire_npcs(&snapshot.npcs);
    let mut bytes = HEADER.to_vec();
    bytes.extend(bitcode::encode(&(base, npcs)));
    fs::write(path, bytes).expect("write raw skill save");
}

#[test]
fn invalid_skill_builds_reject_checkpoint_without_editing_file_or_live_state() {
    use crate::skills::SkillModifiers;

    let catalog = crate::content::test_skills();
    let footwork = ContentId::new("footwork");
    let battlemage = ContentId::new("battlemage");
    let footwork_def = catalog.get(footwork).expect("footwork exists");
    let footwork_over_cap = u8::try_from(footwork_def.max_rank() + 1).expect("cap fits in u8");
    let footwork_req = footwork_def.ranks[0].requirements[0];
    let baseline_skills = SkillRanks::default().with_rank(footwork, 1);
    let baseline_progress = CharacterProgress {
        level: crate::level::Level::new(4).expect("valid level"),
        unspent: 2,
        // Two earned points, one spent on the baseline rank.
        skill_unspent: 1,
        granted_skill_points: 0,
    };
    let baseline_ranks = attribute_ranks_meeting(catalog, &baseline_skills);
    let baseline_mods =
        SkillModifiers::derive(catalog, &baseline_skills).expect("baseline modifiers");

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.entity_mut(player).insert((
        baseline_ranks.clone(),
        baseline_progress,
        Experience(0),
        baseline_skills.clone(),
        baseline_mods.clone(),
    ));
    interact_with(&mut world, bed);
    let baseline_checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("baseline checkpoint")
        .clone();

    let mut unknown = baseline_checkpoint.clone();
    unknown.progression = SavedProgress::capture(
        &baseline_ranks,
        baseline_progress,
        &SkillRanks::default().with_rank(ContentId::new("removed_perk"), 1),
    );
    let mut over_cap = baseline_checkpoint.clone();
    over_cap.progression = SavedProgress::capture(
        &baseline_ranks,
        baseline_progress,
        &SkillRanks::default().with_rank(footwork, footwork_over_cap),
    );
    let mut unmet = baseline_checkpoint.clone();
    unmet.progression = SavedProgress::capture(
        &baseline_ranks
            .clone()
            .with_rank(footwork_req.attribute, footwork_req.minimum - 1),
        baseline_progress,
        &baseline_skills,
    );
    let bm_skills = SkillRanks::default().with_rank(battlemage, 1);
    let mut disconnected = baseline_checkpoint.clone();
    disconnected.progression = SavedProgress::capture(
        &attribute_ranks_meeting(catalog, &bm_skills),
        baseline_progress,
        &bm_skills,
    );
    let overspent_skills = SkillRanks::default().with_rank(footwork, 2);
    let mut overspent = baseline_checkpoint.clone();
    overspent.progression = SavedProgress::capture(
        &attribute_ranks_meeting(catalog, &overspent_skills),
        CharacterProgress {
            level: crate::level::Level::new(2).expect("valid level"),
            unspent: 0,
            skill_unspent: 0,
            granted_skill_points: 0,
        },
        &overspent_skills,
    );
    // A pool inflated by one point without a recorded grant no longer
    // accounts for the earned total, so the same validation that rejects
    // overspent builds rejects the tampered pool.
    let mut inflated_pool = baseline_checkpoint.clone();
    let mut inflated_progress = baseline_progress;
    inflated_progress.skill_unspent += 1;
    inflated_pool.progression =
        SavedProgress::capture(&baseline_ranks, inflated_progress, &baseline_skills);

    assert_bypassed_builds_load(
        &world,
        &[("unmet-attr", unmet), ("disconnected", disconnected)],
    );

    let cases: [(&str, Option<(&str, u8)>, Snapshot, Option<&str>); 6] = [
        (
            "bad-id",
            Some(("Bad ID", 1)),
            baseline_checkpoint.clone(),
            None,
        ),
        ("unknown", None, unknown, Some("unknown skill removed_perk")),
        (
            "zero-rank",
            Some(("footwork", 0)),
            baseline_checkpoint.clone(),
            None,
        ),
        ("over-cap", None, over_cap, Some("exceeds its cap")),
        ("overspent", None, overspent, Some("spent 2 skill points")),
        (
            "inflated-pool",
            None,
            inflated_pool,
            Some("does not account for"),
        ),
    ];
    for (label, raw_wire, snapshot, expected_error) in cases {
        let bad_dir = TestDirectory::new();
        let bad_path = bad_dir.0.join(format!("{label}.save"));
        if let Some((raw_id, rank)) = raw_wire {
            write_raw_skill_save(&bad_path, &snapshot, raw_id, rank);
        } else {
            write_save(&bad_path, &snapshot).expect("write invalid skill checkpoint");
        }
        let before = fs::read(&bad_path).expect("read invalid file before load");
        let mut slot = SaveSlot::open(Some(bad_dir.0.clone()));
        let mut run = RunSave(world.resource::<RunSave>().0.clone());
        assert!(
            !slot.load_into(
                0,
                &mut run,
                test_items(),
                test_placements(),
                test_powers(),
                test_recipes(),
                catalog,
            ),
            "{label} must be rejected"
        );
        if let Some(expected) = expected_error {
            let error = slot.error().expect("catalog rejection error");
            assert!(error.contains(expected), "{label}: {error}");
        } else {
            assert!(slot.entries[0].name.is_none(), "{label} is unreadable");
        }
        assert_eq!(fs::read(&bad_path).expect("invalid file untouched"), before);
        assert_eq!(
            run.checkpoint().expect("baseline retained").progression,
            baseline_checkpoint.progression
        );
        assert_eq!(world.get::<SkillRanks>(player), Some(&baseline_skills));
        assert_eq!(world.get::<SkillModifiers>(player), Some(&baseline_mods));
    }

    assert_saving_invalid_live_build_is_refused(
        &mut world,
        bed,
        player,
        SkillRanks::default().with_rank(footwork, 2),
    );
}

/// Console bypasses can leave attribute minimums unmet or perks cut off
/// from the centre; those checkpoints still load.
fn assert_bypassed_builds_load(world: &World, checkpoints: &[(&str, Snapshot)]) {
    for (label, snapshot) in checkpoints {
        let directory = TestDirectory::new();
        write_save(&directory.0.join(format!("{label}.save")), snapshot)
            .expect("write bypassed skill checkpoint");
        let mut slot = SaveSlot::open(Some(directory.0.clone()));
        let mut run = RunSave(world.resource::<RunSave>().0.clone());
        assert!(
            slot.load_into(
                0,
                &mut run,
                test_items(),
                test_placements(),
                test_powers(),
                test_recipes(),
                crate::content::test_skills(),
            ),
            "{label} must load: {:?}",
            slot.error()
        );
    }
}

/// Saving an invalid live skill build is refused without touching disk
/// or live state.
fn assert_saving_invalid_live_build_is_refused(
    world: &mut World,
    bed: Entity,
    player: Entity,
    overspent: SkillRanks,
) {
    let save_dir = TestDirectory::new();
    world.insert_resource(SaveSlot::open(Some(save_dir.0.clone())));
    world.entity_mut(player).insert(overspent);
    interact_with(world, bed);
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, 1);
    assert_eq!(
        fs::read_dir(&save_dir.0).expect("empty save dir").count(),
        0
    );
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
    nemi_flee.set_residence(Vec3::new(9.0, 0.0, 9.0));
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
    isera_flee.set_residence(Vec3::new(-6.0, 0.9, 14.0));
    let isera = world
        .spawn((
            NpcId::Isera,
            Transform::from_translation(isera_pose),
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
    let vey_homebound = crate::crossing::village::SavedHomebound { delay_seconds: 0.7 };
    let vey = world
        .spawn((
            NpcId::Vey,
            Transform::from_translation(vey_pose),
            Health::new(55.0),
            HealthRecovery::character(2.0),
            FleeState::civilian(),
            crate::crossing::village::Homebound::restore(NpcId::Vey, &vey_homebound),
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
                Transform::from_xyz(-2.38, 0.0, -0.2),
                Health::new(55.0),
                HealthRecovery::character(2.0),
                crate::crossing::CaravanBody {
                    size: crate::crossing::VILLAGER_BODY_SIZE,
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
        Vec3::ONE,
        "appearance scale lives on the visual child, never on the restored actor"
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
        Vec3::ONE,
        "restoration never multiplies or invents a villager's visual scale"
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
        world.write_message(SleepWithoutSaving::new(entity));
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

    world.insert_resource(crate::combat::CombatState::Engaged);
    interact_with(world, interior_bed);
    sleep_attempt(world, interior_bed);
    assert_untouched(world, &dir, "combat");
    world.insert_resource(crate::combat::CombatState::Clear);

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
