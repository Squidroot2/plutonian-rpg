use super::common::*;

#[test]
fn bed_save_preserves_scrip_and_merchant_state_and_restocks_after_six_sleeps() {
    use crate::{attributes::PriceMultiplier, trading::buy_price};

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    let items = test_items();
    let merchant_id = ShopId::new("tovan");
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
        .apply_catalogs(SaveCatalogs {
            areas: &crate::content::test_areas(),
            items,
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        })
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
    let merchant_id = ShopId::new("tovan");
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
        .apply_catalogs(SaveCatalogs {
            areas: &crate::content::test_areas(),
            items: test_items(),
            shops: crate::content::test_shops(),
            npcs: &crate::content::test_npcs(),
            placements: crate::content::test_placements(),
            powers: crate::content::test_powers(),
            recipes: crate::content::test_recipes(),
            skills: crate::content::test_skills(),
        })
        .expect_err("non-tradable stock must be rejected");
    assert!(error.contains("non-tradable"), "{error}");
}

#[test]
fn tovan_shop_unlock_survives_bed_save_and_restore() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let tovan = ShopId::new("tovan");
    assert!(!world.resource::<ShopUnlocks>().is_unlocked(tovan));

    world.resource_mut::<ShopUnlocks>().unlock(tovan);
    interact_with(&mut world, bed);

    let saved = read_save(&dir.path()).expect("read shop unlock checkpoint");
    assert!(saved.world.unlocked_shops.contains(&tovan));

    world.resource_mut::<ShopUnlocks>().replace(BTreeSet::new());
    world.insert_resource(RunSave(Some(Arc::new(saved))));
    world
        .run_system_once(restore_actors)
        .expect("restore shop unlock flag");
    assert!(world.resource::<ShopUnlocks>().is_unlocked(tovan));
}

/// Tovan's one-time sale commits through the dialogue seam, persists at the
/// bed, and cannot pay a second time after the checkpoint is reloaded.
#[test]
fn tovan_sale_pays_once_across_bed_save_and_reload() {
    use crate::{
        attributes::PriceMultiplier,
        quest::{FactId, MYCELIUM_GOAL, TOVANS_MYCELIUM},
        trading::item_prices,
    };

    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.insert_resource(test_items().clone());
    let dialogue = crate::dialogue::test_catalog();

    let mut journal = test_relay_journal();
    journal.record(QuestAction::CaravanArrived);
    journal.record_fact(FactId::new("accepted_tovan_mycelium"));
    assert!(journal.expects_fact(FactId::new("showed_tovan_mycelium")));
    world.insert_resource(journal);

    let mut inventory = Inventory::default();
    assert!(inventory.add(ItemKind::Mycelium, MYCELIUM_GOAL, test_items()));
    world.entity_mut(player).insert((inventory, Scrip(0)));
    let expected_payout = item_prices(test_items(), ItemKind::Mycelium, PriceMultiplier::default())
        .expect("mycelium is tradable")
        .sell
        * u64::from(MYCELIUM_GOAL);
    assert_eq!(
        run_dialogue_topic(&mut world, &dialogue, NpcId::Tovan, "show_mycelium").as_deref(),
        Some("samples_examined")
    );
    assert_eq!(
        world.get::<Scrip>(player).expect("player scrip").get(),
        expected_payout
    );
    assert!(
        world
            .resource::<ShopUnlocks>()
            .is_unlocked(ShopId::new("tovan"))
    );

    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read sale checkpoint");
    assert!(saved.world.unlocked_shops.contains(&ShopId::new("tovan")));
    assert_eq!(saved.player_scrip(), Scrip(expected_payout));

    // Reload into a wiped live session and restore from the checkpoint.
    world.insert_resource(test_journal());
    world
        .entity_mut(player)
        .insert((Inventory::<ItemKind>::default(), Scrip(0)));
    world.resource_mut::<ShopUnlocks>().replace(BTreeSet::new());
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let mut run = RunSave::default();
    assert!(
        slot.load_into(
            0,
            &mut run,
            SaveCatalogs {
                items: test_items(),
                shops: crate::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: test_placements(),
                powers: test_powers(),
                recipes: test_recipes(),
                skills: crate::content::test_skills(),
                areas: &crate::content::test_areas(),
            },
        ),
        "checkpoint loads: {:?}",
        slot.error()
    );
    // Install the restored session pieces (journal, inventory, scrip) from
    // the loaded checkpoint, then restore actors for the shop flags.
    let checkpoint = run.checkpoint().expect("validated checkpoint").clone();
    world.insert_resource(restore_test_journal(&checkpoint.journal));
    world
        .entity_mut(player)
        .insert((checkpoint.inventory.clone(), checkpoint.player_scrip()));
    world.insert_resource(run);
    world
        .run_system_once(restore_actors)
        .expect("restore reloaded checkpoint");

    assert!(
        world
            .resource::<ShopUnlocks>()
            .is_unlocked(ShopId::new("tovan"))
    );
    assert_eq!(
        world.get::<Scrip>(player).expect("player scrip").get(),
        expected_payout
    );
    assert_eq!(
        world
            .get::<Inventory>(player)
            .expect("player inventory")
            .count(ItemKind::Mycelium),
        0
    );
    assert!(
        world
            .resource::<QuestJournal>()
            .is_complete(TOVANS_MYCELIUM)
    );

    // The handoff is spent: choosing the topic again pays nothing.
    assert_eq!(
        run_dialogue_topic(&mut world, &dialogue, NpcId::Tovan, "show_mycelium"),
        None
    );
    assert_eq!(
        world.get::<Scrip>(player).expect("player scrip").get(),
        expected_payout
    );
}

fn replace_once(file: &str, target: &str, replacement: &str) -> String {
    let (head, tail) = file
        .split_once(target)
        .unwrap_or_else(|| panic!("fixture must contain {target:?}"));
    format!("{head}{replacement}{tail}")
}

fn quartermaster_data_root() -> (
    crate::content::test_support::TempDataRoot,
    crate::content::LoadedCatalogs,
    crate::dialogue::DialogueCatalog,
) {
    use crate::content::{CatalogSelection, load_catalogs, test_support::TempDataRoot};

    let temp = TempDataRoot::copy_shipped("data-only-merchant-encounter");
    let append_ron = |relative: &str, entry: &str| {
        let path = temp.path().join(relative);
        let file = std::fs::read_to_string(&path).expect("read fixture catalog");
        let list = file.trim_end().strip_suffix(']').expect("list closes");
        std::fs::write(path, format!("{list}{entry}]")).expect("write fixture catalog");
    };
    append_ron(
        "shops/catalog.shop.ron",
        r#"(id: "quartermaster_shop", purse: 200, stock: [(item: "scrap", quantity: 5), (item: "methane_ice", quantity: 3)]),"#,
    );
    append_ron(
        "npcs/catalog.npc.ron",
        r#"(id: "quartermaster", name: "Quartermaster", area: "nivalis_basin", shop: Some("quartermaster_shop"), flight: civilian, interrupt_dialogue: true),"#,
    );
    let dialogue_path = temp.path().join("dialogue/campaign.dialogue.ron");
    let dialogue_file = std::fs::read_to_string(&dialogue_path).expect("read dialogue fixture");
    let profile = r#"(id: "quartermaster", name: "Quartermaster", topics: [
        (id: "open_shop", label: "Open shop", reply: Outcomes([
            (id: "opened", effects: [UnlockShop("quartermaster_shop")], text: "Take a look."),
        ])),
        (id: "trade", label: "Trade", reply: Trade),
        (id: "accept_stores", label: "Need a hand?",
            when: [CanStartOnFact(quest: "quartermaster_stores", fact: "accepted_quartermaster_stores")],
            reply: Outcomes([
                (id: "accepted", effects: [RecordFact("accepted_quartermaster_stores")], text: "Count the stores."),
            ])),
        (id: "report_stores", label: "The stores are counted.",
            when: [ExpectsFact("counted_quartermaster_stores")],
            reply: Outcomes([
                (id: "reported", effects: [RecordFact("counted_quartermaster_stores")], text: "Good."),
            ])),
    ]),"#;
    std::fs::write(
        dialogue_path,
        replace_once(
            &dialogue_file,
            "profiles: [",
            &format!("profiles: [{profile}"),
        ),
    )
    .expect("write dialogue");
    append_ron(
        "facts/catalog.fact.ron",
        r#"(id: "accepted_quartermaster_stores", description: "The player offered to count the quartermaster's stores."),
    (id: "counted_quartermaster_stores", description: "The player told the quartermaster the stores were counted."),"#,
    );
    append_ron(
        "quests/campaign.quest.ron",
        r#"(id: "quartermaster_stores", title: "Count the Stores", completion_xp: 25,
        summary: "The quartermaster wants the stores counted.", completion: "The stores are counted.",
        depends_on: ["quartermaster"], starts_when: [HasFact("accepted_quartermaster_stores")],
        first_objective: "count", objectives: [
            (id: "count", title: "Count the stores", directions: "Tell the quartermaster once you have counted.",
                transitions: [(when: HasFact("counted_quartermaster_stores"), to: Complete)]),
        ]),"#,
    );
    // The door already has an owning rule, so the fixture widens that rule.
    std::fs::write(
        temp.path().join("world/catalog.world.ron"),
        r#"[
            (id: "ilo_rounds_after_waystone_repair", when: QuestCompleted("waystone_repair"),
                applies: NpcRoute(npc: "ilo", route: "ilo_waystone_rounds")),
            (id: "auditor_door_open_at_inn",
                when: Any([Occurred(AuditorAtInn), QuestCompleted("quartermaster_stores")]),
                applies: AuditorDoorOpen),
        ]"#,
    )
    .expect("write world rules");
    let mut catalogs =
        load_catalogs(temp.path(), CatalogSelection::ALL).expect("data-only fixture validates");
    catalogs.placements.encounters_mut().push(
        ron::from_str(r#"(id: "quartermaster_roach", enemy: "relay_roach", area: "nivalis_basin", position: (14.0, 0.0, 14.0), consequential: true)"#)
            .expect("fixture encounter parses"),
    );
    catalogs.placements.npc_placements_mut().push(
        ron::from_str(r#"(id: "quartermaster_post", npc: "quartermaster", area: "nivalis_basin", position: (2.0, 0.0, 4.0), facing_xz: (0.0, 1.0), interaction_height_m: 0.75)"#)
            .expect("fixture placement parses"),
    );
    catalogs
        .placements
        .validate(&catalogs.items, &catalogs.enemies, &catalogs.npcs)
        .expect("added placements validate");
    let dialogue = catalogs.dialogue.take().expect("dialogue loaded");
    (temp, catalogs, dialogue)
}

fn spawn_fixture_actors(world: &mut World, npc: NpcId, encounter: EncounterId) -> (Entity, Entity) {
    use crate::world::SpawnAreaContent;

    // Triggering another Area must not spawn this Nivalis Basin NPC placement.
    world.trigger(SpawnAreaContent {
        area: AreaId::OldRelay,
        seed_pickups: false,
    });
    world.flush();
    assert!(
        world.query::<&NpcId>().iter(world).all(|&id| id != npc),
        "npc placement must not spawn in another Area"
    );

    world.trigger(SpawnAreaContent {
        area: AreaId::NivalisBasin,
        seed_pickups: false,
    });
    world.flush();
    let npc_entity = world
        .query::<(Entity, &NpcId)>()
        .iter(world)
        .find_map(|(entity, &id)| (id == npc).then_some(entity))
        .expect("placed NPC spawned by spawn_npc_placements");
    let enemy_entity = world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == encounter).then_some(entity))
        .expect("placed consequential roach spawned");
    (npc_entity, enemy_entity)
}

fn run_dialogue_topic(
    world: &mut World,
    dialogue: &crate::dialogue::DialogueCatalog,
    speaker: NpcId,
    topic: &str,
) -> Option<String> {
    use crate::{
        attributes::PriceMultiplier,
        dialogue::{DialogueContextMut, choose_topic},
        order::OrderRank,
        powers::KnownPowers,
        skills::SkillRanks,
    };

    world.resource_scope(|world: &mut World, journal: Mut<QuestJournal>| {
        world.resource_scope(|world: &mut World, shop_unlocks: Mut<ShopUnlocks>| {
            world.resource_scope(|world: &mut World, items: Mut<Items>| {
                let mut query = world.query::<(
                    &mut Inventory,
                    &mut Scrip,
                    &mut crate::crafting::KnownRecipes,
                    &SkillRanks,
                    &KnownPowers,
                    &mut OrderRank,
                )>();
                let (inventory, scrip, known_recipes, skills, known_powers, order_rank) =
                    query.single_mut(world).expect("player dialogue state");
                let mut context = DialogueContextMut {
                    journal,
                    inventory,
                    speaker_inventory: None,
                    scrip,
                    known_recipes,
                    items: &items,
                    skills,
                    known_powers,
                    order_rank,
                    background: None,
                    charm: PriceMultiplier::default(),
                    shop_unlocks,
                    can_trade: false,
                    guards_hostile: false,
                    pending_alarms: None,
                };
                choose_topic(dialogue, speaker, topic, &mut context)
            })
        })
    })
}

fn spawn_closed_door(world: &mut World) -> Entity {
    use crate::crossing::{AuditorDoor, auditor_door_closed};

    world
        .spawn((
            AuditorDoor,
            Transform::from_translation(auditor_door_closed()),
        ))
        .id()
}

/// Run the door's rule once, then report where the door stands.
fn settle_door(world: &mut World, door: Entity) -> Vec3 {
    world
        .run_system_once(crate::crossing::sync_auditor_door)
        .expect("door rule runs");
    world
        .get::<Transform>(door)
        .expect("door transform")
        .translation
}

/// The quest and door condition the fixture adds, followed from offer to restore.
struct StoresQuest {
    quests: crate::quest::QuestCatalog,
    facts: crate::quest::FactCatalog,
    door: Entity,
}

impl StoresQuest {
    const ID: crate::quest::QuestId = crate::quest::QuestId::new("quartermaster_stores");

    fn install(
        world: &mut World,
        data_root: &std::path::Path,
        catalogs: &crate::content::LoadedCatalogs,
    ) -> Self {
        let quests = catalogs.quests.clone().expect("quests loaded");
        world.insert_resource(QuestJournal::new_with_auto_track(
            quests.clone(),
            crate::world::WorldLayout::Campaign,
            true,
        ));
        world.insert_resource(catalogs.world_rules.clone().expect("world rules loaded"));
        Self {
            quests,
            facts: crate::content::composition::compose_from_root(data_root)
                .expect("fixture facts"),
            door: spawn_closed_door(world),
        }
    }

    fn complete(&self, world: &mut World, dialogue: &crate::dialogue::DialogueCatalog, npc: NpcId) {
        use crate::crossing::{auditor_door_closed, auditor_door_open};

        assert_eq!(
            run_dialogue_topic(world, dialogue, npc, "accept_stores").as_deref(),
            Some("accepted")
        );
        assert_eq!(settle_door(world, self.door), auditor_door_closed());
        assert_eq!(
            run_dialogue_topic(world, dialogue, npc, "report_stores").as_deref(),
            Some("reported")
        );
        let reward = world
            .resource::<QuestJournal>()
            .completion_reward(Self::ID)
            .expect("the fixture quest has a reward");
        assert_eq!(
            world.resource_mut::<QuestJournal>().take_completion_xp(),
            reward
        );
        assert_eq!(settle_door(world, self.door), auditor_door_open());
    }

    /// Rebuild the journal and the door from the checkpoint, as loading does.
    fn assert_restored(self, world: &mut World, run: &RunSave, npcs: &crate::content::Npcs) {
        let checkpoint = run.checkpoint().expect("validated checkpoint");
        let journal = QuestJournal::from_snapshot(
            self.quests,
            crate::world::WorldLayout::Campaign,
            &checkpoint.journal,
            npcs,
            &self.facts,
        )
        .expect("saved journal resolves against the fixture");
        assert!(journal.is_complete(Self::ID));
        world.insert_resource(journal);
        assert_eq!(
            world.resource_mut::<QuestJournal>().take_completion_xp(),
            0,
            "loading pays no completion XP again"
        );
        world.entity_mut(self.door).despawn();
        let door = spawn_closed_door(world);
        assert_eq!(
            settle_door(world, door),
            crate::crossing::auditor_door_open()
        );
    }
}

#[test]
fn data_only_merchant_quest_and_world_change_lifecycle() {
    use crate::{
        attributes::PriceMultiplier,
        loading::EnemyVisuals,
        trading::{ShopUnlocks, buy_price},
        world::WorldLayout,
    };

    let (temp, catalogs, dialogue) = quartermaster_data_root();
    let qm_npc = NpcId::parse("quartermaster").expect("valid NPC ID");
    let qm_shop = ShopId::new("quartermaster_shop");
    let tovan_shop = ShopId::new("tovan");
    let roach_id = EncounterId::Added(ContentId::new("quartermaster_roach"));
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.insert_resource(catalogs.items.clone());
    world.insert_resource(catalogs.shops.clone());
    world.insert_resource(catalogs.npcs.clone());
    world.insert_resource(catalogs.enemies.clone());
    world.insert_resource(catalogs.placements.clone());
    let mut gltfs = Assets::<bevy::gltf::Gltf>::default();
    let character_handle = gltfs.add(crate::loading::test_gltf());
    world.insert_resource(gltfs);
    world.insert_resource(crate::loading::GameAssets::test_stub(
        &catalogs.items,
        character_handle,
    ));
    world.insert_resource(WorldLayout::Campaign);
    world.insert_resource(EnemyVisuals::test_all_stubs());
    world.add_observer(crate::content::spawn_encounters_for_test);
    world.add_observer(crate::crossing::spawn_npc_placements);
    let stores_quest = StoresQuest::install(&mut world, temp.path(), &catalogs);

    let (qm, roach) = spawn_fixture_actors(&mut world, qm_npc, roach_id);
    let speaker = world
        .get::<crate::dialogue::Speaker>(qm)
        .expect("speaker attached");
    assert_eq!(speaker.area, AreaId::NivalisBasin);
    assert!((speaker.point(&Transform::IDENTITY).y - 0.75).abs() < 1e-5);
    assert_eq!(
        world.get::<Merchant>(qm).expect("merchant attached").id(),
        qm_shop
    );
    assert_eq!(
        run_dialogue_topic(&mut world, &dialogue, qm_npc, "open_shop").as_deref(),
        Some("opened")
    );
    assert!(world.resource::<ShopUnlocks>().is_unlocked(qm_shop));
    assert!(!world.resource::<ShopUnlocks>().is_unlocked(tovan_shop));

    stores_quest.complete(&mut world, &dialogue, qm_npc);

    let charm = *world
        .get::<PriceMultiplier>(player)
        .expect("player charm multiplier");
    let scrap_cost = buy_price(
        catalogs.items[ItemKind::Scrap]
            .base_value()
            .expect("scrap tradable"),
        charm,
    );
    world.entity_mut(player).insert(Scrip(500));
    {
        let mut bag = Inventory::default();
        let mut scrip = *world.get::<Scrip>(player).expect("player scrip");
        world
            .get_mut::<Merchant>(qm)
            .expect("quartermaster merchant")
            .buy(
                ItemKind::Scrap,
                2,
                &catalogs.items,
                charm,
                0,
                &mut bag,
                &mut scrip,
            )
            .expect("buy scrap");
        world.entity_mut(player).insert((bag, scrip));
    }
    world
        .get_mut::<Health>(roach)
        .expect("roach health")
        .set_current(0.0);
    world.entity_mut(roach).insert(Dead);
    world
        .get_mut::<CorpseLoot>(roach)
        .expect("roach loot")
        .stacks
        .clear();

    capture_area_records(&mut world, AreaId::NivalisBasin);
    assert!(world.despawn(qm) && world.despawn(roach));
    let (qm_return, roach_return) = spawn_fixture_actors(&mut world, qm_npc, roach_id);
    restore_area_records(&mut world, AreaId::NivalisBasin, LiveRestoreMode::Reentry);
    let returned = world.get::<Merchant>(qm_return).expect("returned merchant");
    assert_eq!(returned.stock_of(ItemKind::Scrap), 3);
    assert_eq!(returned.purse(), 200 + scrap_cost * 2);
    assert!(world.get::<Dead>(roach_return).is_some());

    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read checkpoint");
    assert!(saved.world.unlocked_shops.contains(&qm_shop));
    assert!(!saved.world.unlocked_shops.contains(&tovan_shop));
    assert!(saved.encounters[&roach_id].actor.dead);

    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    let mut run = RunSave::default();
    let areas = crate::content::test_areas();
    let npcs = crate::content::test_npcs();
    assert!(!slot.load_into(
        0,
        &mut run,
        test_save_catalogs(&areas, &npcs, crate::content::test_skills()),
    ));
    assert!(
        slot.error()
            .expect("missing shop rejected")
            .contains("quartermaster_shop")
    );
    assert!(
        slot.load_into(
            0,
            &mut run,
            catalogs
                .save_catalogs()
                .expect("the ALL selection always loads the skill graph"),
        )
    );

    world.resource_mut::<ShopUnlocks>().replace(BTreeSet::new());
    stores_quest.assert_restored(&mut world, &run, &catalogs.npcs);
    assert!(world.despawn(qm_return) && world.despawn(roach_return));
    let (qm_reload, roach_reload) = spawn_fixture_actors(&mut world, qm_npc, roach_id);
    world.insert_resource(run);
    world
        .run_system_once(restore_actors)
        .expect("restore reloaded checkpoint");
    assert!(world.resource::<ShopUnlocks>().is_unlocked(qm_shop));
    assert!(!world.resource::<ShopUnlocks>().is_unlocked(tovan_shop));
    let reloaded = world.get::<Merchant>(qm_reload).expect("reloaded merchant");
    assert_eq!(reloaded.stock_of(ItemKind::Scrap), 3);
    assert_eq!(reloaded.purse(), 200 + scrap_cost * 2);
    assert!(world.get::<Dead>(roach_reload).is_some());

    world.resource_mut::<RespawnClock>().day = RESTOCK_DAYS - 1;
    world.write_message(SleepWithoutSaving::new(bed));
    world
        .run_system_once(sleep_without_saving)
        .expect("restock sleep");
    let restocked = world
        .get::<Merchant>(qm_reload)
        .expect("restocked merchant");
    assert_eq!(restocked.stock_of(ItemKind::Scrap), 5);
    assert_eq!(restocked.stock_of(ItemKind::MethaneIce), 3);
    assert_eq!(restocked.purse(), 200);
    assert_eq!(restocked.restock_started_day(), None);
}

#[test]
fn merchant_stock_follows_its_npc_home_across_departure_and_checkpoint_load() {
    use crate::content::{CatalogSelection, load_catalogs, test_support::TempDataRoot};

    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let mut checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save")
        .clone();
    let temp = TempDataRoot::copy_shipped("merchant-stock-home");
    let shops_path = temp.path().join("shops/catalog.shop.ron");
    let shops_file = std::fs::read_to_string(&shops_path).expect("read shops fixture");
    let shops_list = shops_file
        .trim_end()
        .strip_suffix(']')
        .expect("list closes");
    std::fs::write(
        shops_path,
        format!(
            r#"{shops_list}(id: "aumer_shop", purse: 77, stock: [(item: "scrap", quantity: 3)]),]"#
        ),
    )
    .expect("write shops fixture");
    let npcs_path = temp.path().join("npcs/catalog.npc.ron");
    let npcs_file = std::fs::read_to_string(&npcs_path).expect("read npcs fixture");
    let normalized = npcs_file.replace("\r\n", "\n");
    let patched_npcs = replace_once(
        &normalized,
        "id: \"aumer\",\n        name: \"Master Aumer\",\n        area: \"clara_abbey\",",
        "id: \"aumer\",\n        name: \"Master Aumer\",\n        area: \"clara_abbey\",\n        shop: Some(\"aumer_shop\"),",
    );
    std::fs::write(npcs_path, patched_npcs).expect("write npcs fixture");
    let catalogs =
        load_catalogs(temp.path(), CatalogSelection::ALL).expect("merchant home fixture validates");
    let npcs = catalogs.npcs;
    let npc = NpcId::Aumer;
    let area = npcs.area(npc);
    assert_eq!(area, AreaId::ClaraAbbey);
    let id = ShopId::new("aumer_shop");
    assert_eq!(npcs.shop_owner(id), Some(npc));
    let merchant = Merchant::new(id, BTreeMap::from([(ItemKind::Scrap, 3)]), 77);
    let saved = merchant.saved_after_sleep(0);
    checkpoint.merchants.insert(id, saved.clone());
    world.insert_resource(npcs.clone());
    world.spawn(merchant);

    capture_area_records(&mut world, AreaId::default());
    capture_area_records(&mut world, area);
    let captured = world.resource::<LiveAreaRecords>();
    let loaded = LiveAreaRecords::for_new_session(
        Some(&checkpoint),
        &npcs,
        test_placements(),
        None,
        &crate::content::test_areas().ids().collect::<Vec<_>>(),
        &[],
        AreaId::default(),
    );
    for records in [captured, &loaded] {
        assert!(!records.state(AreaId::default()).merchants.contains_key(&id));
        assert_eq!(
            records
                .state(area)
                .merchants
                .get(&id)
                .expect("merchant at NPC home")
                .saved_after_sleep(0),
            saved,
        );
    }
}
