pub(crate) use super::super::*;
pub(crate) use crate::trading::RESTOCK_DAYS;
pub(crate) use crate::{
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
pub(crate) use bevy::{asset::AssetPlugin, ecs::system::RunSystemOnce, state::app::StatesPlugin};

pub(crate) struct TestDirectory(pub(crate) PathBuf);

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

pub(crate) fn bed_world(path: PathBuf) -> (World, Entity, Entity, Entity) {
    bed_world_with_placements(path, crate::content::test_placements())
}

pub(crate) fn bed_world_with_placements(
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

pub(crate) fn interact_with(world: &mut World, entity: Entity) {
    world.resource_mut::<Messages<SaveAtBed>>().clear();
    world.write_message(SaveAtBed::new(entity));
    world.run_system_once(save_at_bed).expect("bed save system");
}

pub(crate) fn find_encounter(world: &mut World, id: EncounterId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, found)| (*found == id).then_some(entity))
        .expect("test encounter exists")
}

/// Kill a consequential guard and a disposable worm, leaving loot on both.
pub(crate) fn stage_corpses(world: &mut World) -> (Entity, Entity) {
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

/// Complete `last_light` in the world's journal and drain its XP, as the
/// experience system would before a bed interaction in the real schedule.
pub(crate) fn complete_last_light(world: &mut World) -> u64 {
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
pub(crate) fn stage_banked_rest(
    world: &mut World,
    player: Entity,
) -> (Experience, CharacterProgress) {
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
pub(crate) fn projected_after_rest(
    world: &World,
    player: Entity,
) -> (Experience, CharacterProgress) {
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
pub(crate) fn joint_draft_for(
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
pub(crate) fn joint_allocation_for(
    world: &World,
    player: Entity,
    increases: [u8; crate::attributes::AttributeId::VARIANTS.len()],
    skill_buys: &[(&str, u8)],
) -> crate::attributes::ValidatedAllocation {
    joint_draft_for(world, player, increases, skill_buys)
        .confirm_with_skills(world.resource::<Skills>())
        .expect("staged joint allocation is valid")
}

pub(crate) fn rest_save_at_bed_mode(
    world: &mut World,
    bed: Entity,
    player: Entity,
    expected_xp: u64,
) {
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

pub(crate) fn rest_plain_sleep_mode(
    world: &mut World,
    bed: Entity,
    player: Entity,
    expected_xp: u64,
) {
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

pub(crate) fn rest_save_with_allocation_mode(world: &mut World, bed: Entity, player: Entity) {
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

pub(crate) fn rest_plain_with_allocation_mode(world: &mut World, bed: Entity, player: Entity) {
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

pub(crate) fn rest_failed_allocation_mode(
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

pub(crate) fn rest_plain_skill_only_mode(world: &mut World, bed: Entity, player: Entity) {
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

pub(crate) fn rest_invalidated_joint_mode(world: &mut World, bed: Entity, player: Entity) {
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

pub(crate) fn rest_refused_inn_bed_mode(world: &mut World, player: Entity) {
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

/// Assert the live morning a joint night installs: both confirmed rank
/// sets, their derived effects, and the projected XP and banked remains.
pub(crate) fn assert_joint_morning(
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
pub(crate) fn joint_night(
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

/// Committed inspector fixture in inspect/create JSON form.
///
/// Tests build a current-version binary from this source, so editing
/// the JSON changes what the tests inspect.
pub(crate) const INSPECTOR_JSON: &str = include_str!("../../../tests/fixtures/inspector.json");

pub(crate) struct SeededSleepStatuses {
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
pub(crate) fn seed_sleep_statuses(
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

pub(crate) fn assert_sleep_statuses_preserved(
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

pub(crate) fn assert_sleep_statuses_cleared(world: &mut World, event_id: u64, phase: &str) {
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
pub(crate) fn assert_checkpoint_restoration_starts_clean(
    dir: &TestDirectory,
    checkpoint: Snapshot,
) {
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

pub(crate) fn guard_entity(world: &mut World, post: GuardPost) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == EncounterId::Guard(post)).then_some(entity))
        .expect("guard fixture")
}

pub(crate) fn encounter_entity(world: &mut World, id: ContentId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, found)| (*found == EncounterId::Added(id)).then_some(entity))
        .expect("the cave encounter is in the checkpoint fixture")
}

pub(crate) fn encountered_cave_actors(world: &mut World) -> [Entity; 3] {
    [
        crate::content::ContentId::new("cave_first_west_hushcap"),
        crate::content::ContentId::new("cave_split_worm"),
        crate::content::ContentId::new("cave_gallery_roach"),
    ]
    .map(|id| encounter_entity(world, id))
}

pub(crate) fn set_save_modified(path: &Path, seconds: u64) {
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
pub(crate) fn picker_loaded_checkpoint(dir: &Path, title: bool, older: bool) -> Snapshot {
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
pub(crate) fn submit_name_then_confirm_profession(app: &mut App) {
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

pub(crate) fn worm_nest_renewal_placements() -> Placements {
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

pub(crate) fn init_session_reset_resources(world: &mut World) {
    world.init_resource::<Messages<Hit>>();
    world.init_resource::<Messages<ConfirmedHit>>();
    world.init_resource::<Messages<ActorDefeated>>();
    world.insert_resource(crate::content::test_enemies().clone());
    world.insert_resource(crate::loading::EnemyVisuals::test_stub(
        &crate::roach::MODEL,
    ));
}

pub(crate) fn kill_encounter(world: &mut World, id: EncounterId, area: Area, loot: Vec<Pickup>) {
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

pub(crate) fn reload_with_placements(
    dir: &TestDirectory,
    placements: &Placements,
    save: Snapshot,
) -> World {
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

pub(crate) fn attribute_ranks_meeting(catalog: &Skills, skills: &SkillRanks) -> AttributeRanks {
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

pub(crate) fn assert_progression_json_shape(path: &Path, expected_skills: serde_json::Value) {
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

pub(crate) fn reordered_skills(catalog: &Skills) -> Skills {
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

pub(crate) fn write_raw_skill_save(path: &Path, snapshot: &Snapshot, raw_id: &str, rank: u8) {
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

/// Console bypasses can leave attribute minimums unmet or perks cut off
/// from the centre; those checkpoints still load.
pub(crate) fn assert_bypassed_builds_load(world: &World, checkpoints: &[(&str, Snapshot)]) {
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
pub(crate) fn assert_saving_invalid_live_build_is_refused(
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
pub(crate) fn insert_pickup_stubs(world: &mut World) {
    let items = test_items().clone();
    world.insert_resource(items.clone());
    let mut gltfs = Assets::<bevy::gltf::Gltf>::default();
    let pickup_handle = gltfs.add(crate::loading::test_gltf());
    world.insert_resource(gltfs);
    world.insert_resource(crate::loading::GameAssets::test_stub(&items, pickup_handle));
}

pub(crate) fn live_world() -> World {
    let mut world = World::new();
    world.insert_resource(crate::content::test_placements().clone());
    world.init_resource::<LiveAreaRecords>();
    world.init_resource::<OutpostSecurity>();
    world.init_resource::<Messages<ActorDefeated>>();
    world.insert_resource(test_journal());
    insert_pickup_stubs(&mut world);
    world
}

pub(crate) fn fresh_encounter(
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

pub(crate) fn authored_transform(placements: &Placements, id: ContentId) -> Transform {
    let entry = placements
        .encounters()
        .find(|entry| entry.id == id)
        .expect("authored encounter exists");
    Transform::from_translation(entry.position.into())
        .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()))
}

pub(crate) fn despawn_area(world: &mut World, area: Area) {
    let entities: Vec<Entity> = world
        .query::<(Entity, &CorpseLoot)>()
        .iter(world)
        .filter_map(|(entity, loot)| (loot.area == area).then_some(entity))
        .collect();
    for entity in entities {
        world.despawn(entity);
    }
}

pub(crate) fn contributed_reward(amount: u16) -> ExperienceReward {
    let mut reward = ExperienceReward::new(amount);
    reward.player_contributed = true;
    reward
}

pub(crate) fn moth_flight(home: Transform) -> crate::gullet_moth::BoundedFlight {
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

pub(crate) struct LiveFixture {
    pub(crate) worm: Entity,
    pub(crate) moth: Entity,
    pub(crate) settled_moth: Entity,
    pub(crate) guard: Entity,
    pub(crate) nemi: Entity,
    pub(crate) isera: Entity,
    pub(crate) vey: Entity,
    pub(crate) tovan: Entity,
    pub(crate) caravan: Entity,
    pub(crate) gate: Entity,
    pub(crate) player: Entity,
    pub(crate) worm_home: Transform,
    pub(crate) moth_home: Transform,
    pub(crate) guard_home: Transform,
    pub(crate) nemi_pose: Vec3,
    pub(crate) isera_pose: Vec3,
    pub(crate) vey_pose: Vec3,
    pub(crate) mid_fall: Vec3,
    pub(crate) settled_pose: Vec3,
    pub(crate) floor_y: f32,
    pub(crate) gate_y: f32,
    pub(crate) moth_loot: Vec<Pickup>,
    pub(crate) settled_loot: Vec<Pickup>,
    pub(crate) vey_homebound: crate::crossing::village::SavedHomebound,
    pub(crate) captured_flee: SavedFleeState,
}

pub(crate) fn stage_live_encounters(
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

pub(crate) fn stage_live_people(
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

pub(crate) fn stage_live_originals(world: &mut World) -> LiveFixture {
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

pub(crate) struct FreshFixture {
    pub(crate) worm: Entity,
    pub(crate) moth: Entity,
    pub(crate) settled_moth: Entity,
    pub(crate) guard: Entity,
    pub(crate) nemi: Entity,
    pub(crate) isera: Entity,
    pub(crate) vey: Entity,
    pub(crate) tovan: Entity,
    pub(crate) caravan: Entity,
    pub(crate) gate: Entity,
    pub(crate) wagons: [Entity; 2],
    pub(crate) worm_pose: Transform,
    pub(crate) guard_pose: Transform,
}

pub(crate) fn spawn_live_fresh(world: &mut World, fixture: &LiveFixture) -> FreshFixture {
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

pub(crate) fn assert_live_rebuilt(world: &World, fixture: &LiveFixture, fresh: &FreshFixture) {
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

pub(crate) fn assert_live_people_rebuilt(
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

pub(crate) fn stage_dead(world: &mut World, entity: Entity, area: Area, stacks: Vec<Pickup>) {
    world
        .get_mut::<Health>(entity)
        .expect("staged health")
        .set_current(0.0);
    world
        .entity_mut(entity)
        .insert((Dead, CorpseLoot { stacks, area }));
}

pub(crate) struct SurfaceStaging {
    pub(crate) nemi: Entity,
    pub(crate) innkeeper: Entity,
    pub(crate) merchant: Entity,
    pub(crate) surface_drop: Entity,
    pub(crate) relay_victim: EncounterId,
    pub(crate) surface_disposable: EncounterId,
    pub(crate) renewing_pickup: ContentId,
    pub(crate) merchant_id: ContentId,
    pub(crate) experience: Experience,
    pub(crate) level: crate::level::Level,
}

/// Durable Surface state worth preserving across an interior bed save:
/// a wounded, credited Nemi; a dead innkeeper; a restock-due merchant;
/// hostile guards; a dead consequential worm with loot; a dead Relay
/// disposable with loot; and a loose Surface pickup.
pub(crate) fn stage_surface_state(world: &mut World) -> SurfaceStaging {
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

pub(crate) struct InteriorBedFixture {
    pub(crate) world: World,
    pub(crate) tent_bed: Entity,
    pub(crate) interior_bed: Entity,
    pub(crate) player: Entity,
    pub(crate) resident_worm: Entity,
    pub(crate) staging: SurfaceStaging,
}

/// A WormNest-resident world whose Surface and Old Relay exist only as
/// absent live records, with the clock one sleep short of Surface
/// renewal and merchant restock.
pub(crate) fn interior_bed_world(path: PathBuf) -> InteriorBedFixture {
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
