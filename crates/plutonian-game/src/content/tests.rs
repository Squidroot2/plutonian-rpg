pub(crate) use super::test_support::variant_items;
use super::test_support::{RELAY_PIKE, TempDataRoot, append_entry};
use super::*;

const BASIN_ROACH: &str = r#"
    (
        id: "basin_roach",
        level: 1,
        name: "Basin roach",
        health: 51,
        xp: 82,
        loot: [(reward: Item("relay_pike"), min: 2, max: 2, chance: 1.0)],
        behavior: Roach(
            speed_mps: 3.0,
            bite: (range_m: 1.7, windup_seconds: 0.5, recovery_seconds: 0.9, damage: 18),
        ),
    ),
"#;

pub(crate) fn variant_enemies(items: &Items) -> Enemies {
    let file = append_entry(
        &plutonian_content::test_support::read_shipped_text::<Enemies>(),
        BASIN_ROACH,
    );
    let enemies: Enemies = ron::from_str(&file).expect("variant enemies parse");
    enemies.validate(items).expect("variant enemies validate");
    enemies
}

pub(crate) fn variant_placements(items: &Items, enemies: &Enemies) -> Placements {
    use crate::{inventory::Pickup, storage::ChestId};

    let relay_pike = ItemKind::parse("relay_pike").expect("fixture item ID");
    let mut placements = Placements::default();
    placements.set_starter_stock(vec![
        (ChestId::Lamp, Vec::new()),
        (ChestId::Supply, Vec::new()),
        (
            ChestId::Gear,
            vec![Pickup {
                item: relay_pike,
                quantity: 1,
            }],
        ),
    ]);
    placements.pickups_mut().push(PickupPlacement {
        id: ContentId::new("relay_pike_cache"),
        area: AreaId::NivalisBasin,
        position_local: [5.5, 2.0, 3.0],
        stack: Pickup {
            item: relay_pike,
            quantity: 1,
        },
        renews: false,
    });
    placements.encounters_mut().extend([
        PlacedEncounter {
            id: ContentId::new("basin_roach_site"),
            enemy: ContentId::new("basin_roach"),
            area: AreaId::NivalisBasin,
            position_local: [7.0, 2.0, 110.0],
            yaw_degrees: 0.0,
            consequential: false,
            chamber: None,
            defense_group: None,
            speaker: None,
        },
        PlacedEncounter {
            id: ContentId::new("basin_roach_queen"),
            enemy: ContentId::new("basin_roach"),
            area: AreaId::NivalisBasin,
            position_local: [9.0, 2.0, 110.0],
            yaw_degrees: 0.0,
            consequential: true,
            chamber: None,
            defense_group: None,
            speaker: None,
        },
    ]);
    placements.guard_posts_mut().extend([
        GuardPostPlacement {
            id: ContentId::new("guard_west"),
            npc: NpcId::Sella,
            position_local: [-4.0, 0.0, -8.0],
            facing_xz: [1.0, 0.0],
            interaction_height_m: 0.4,
            consequential: true,
        },
        GuardPostPlacement {
            id: ContentId::new("guard_east"),
            npc: NpcId::Orren,
            position_local: [-4.0, 0.0, -11.0],
            facing_xz: [1.0, 0.0],
            interaction_height_m: 0.4,
            consequential: true,
        },
    ]);
    placements.npc_placements_mut().extend([
        NpcPlacement {
            id: ContentId::new("inn_counter"),
            npc: NpcId::Innkeeper,
            area: AreaId::NivalisBasin,
            position_local: [0.0, 0.0, 0.0],
            facing_xz: [0.0, 1.0],
            interaction_height_m: plutonian_content::SPEAKER_HEIGHT_M,
        },
        NpcPlacement {
            id: ContentId::new("road_camp"),
            npc: NpcId::Ilo,
            area: AreaId::NivalisBasin,
            position_local: [2.0, 0.0, 0.0],
            facing_xz: [0.0, 1.0],
            interaction_height_m: plutonian_content::SPEAKER_HEIGHT_M,
        },
    ]);
    placements
        .validate(items, enemies, &test_npcs())
        .expect("variant placements validate");
    placements
}

#[test]
fn carried_weight_saturates_for_large_authored_weights() {
    use crate::{attributes::MAX_RANK, equipment::Equipment, inventory::Inventory};

    let pike_hg = u64::MAX / 2 + 1;
    let entry = RELAY_PIKE
        .replace("weight_hg: 51", &format!("weight_hg: {pike_hg}"))
        .replace("profile: Spear", "profile: Shortsword");
    let file = append_entry(
        &plutonian_content::test_support::read_shipped_text::<Items>(),
        &entry,
    );
    let items: Items = ron::from_str(&file).expect("large item weights parse");
    items.validate().expect("large item weights validate");
    let pike = ItemKind::parse("relay_pike").expect("fixture item ID");
    let mut bag = Inventory::default();
    let mut equipment = Equipment::default();

    assert!(bag.add(pike, 2, &items));
    assert_eq!(bag.carried_weight_hg(&equipment, &items), u64::MAX);
    assert_eq!(
        equipment.equip(&mut bag, pike, MAX_RANK, MAX_RANK, &items),
        Ok(true)
    );
    assert_eq!(equipment.weight_hg(&items), pike_hg);
    assert_eq!(bag.carried_weight_hg(&equipment, &items), u64::MAX);
    assert!(!crate::attributes::CarryLimits::default().allows_movement(u64::MAX));

    assert_eq!(
        equipment.equip(&mut bag, pike, MAX_RANK, MAX_RANK, &items),
        Ok(true)
    );
    assert_eq!(bag.count(pike), 0);
    assert_eq!(equipment.weight_hg(&items), u64::MAX);
}

/// Add one entry to the front of the dialogue catalog's speaker list.
fn with_profile(dialogue: &str, profile: &str) -> String {
    let (head, tail) = dialogue
        .split_once("profiles: [")
        .expect("the dialogue catalog lists speaker profiles");
    format!("{head}profiles: [{profile}{tail}")
}

fn edit_catalog(temp: &TempDataRoot, relative: &str, edit: impl FnOnce(&str) -> String) {
    let path = temp.path().join(relative);
    let file = std::fs::read_to_string(&path).expect("temp catalog reads");
    std::fs::write(path, edit(&file)).expect("temp catalog writes");
}

const QUARTERMASTER_PROFILE: &str = r#"(id: "quartermaster", name: "Quartermaster",
    topics: [(id: "stores", label: "Ask about the stores", reply: Text("All counted."))]),"#;

const ERRAND: &str = r#"(id: "count_stores", title: "Count the Stores", summary: "Count.",
    completion: "Counted.", completion_xp: 10, depends_on: ["quartermaster"],
    starts_when: [SessionStart], first_objective: "count",
    objectives: [(id: "count", title: "Count", directions: "Count the stores.",
        transitions: [(when: Predicate(HasFact("accepted_find_your_footing")), to: Complete)])]),"#;

#[test]
fn new_npc_and_quest_keys_need_no_rust_registration() {
    let temp = TempDataRoot::copy_shipped("new-identity");
    edit_catalog(&temp, catalog_relative_path::<Npcs>(), |file| {
        append_entry(file, r#"(id: "quartermaster", name: "Quartermaster"),"#)
    });
    edit_catalog(&temp, "dialogue/campaign.dialogue.ron", |file| {
        with_profile(file, QUARTERMASTER_PROFILE)
    });
    edit_catalog(&temp, "quests/campaign.quest.ron", |file| {
        append_entry(file, ERRAND)
    });
    let catalogs = load_catalogs(temp.path(), CatalogSelection::ALL).expect("authored keys load");
    assert!(catalogs.world_rules.is_some(), "ALL selects world rules");
    let npc = NpcId::parse("quartermaster").expect("a valid key");
    let quest = crate::quest::QuestId::parse("count_stores").expect("a valid key");
    assert!(catalogs.npcs.persists_in_checkpoint(npc));
    let mut journal = crate::quest::QuestJournal::new_with_auto_track(
        catalogs.quests.expect("quests were selected"),
        crate::world::WorldLayout::Campaign,
        true,
    );
    assert_eq!(
        journal.status(quest),
        Some(crate::quest::QuestStatus::Active)
    );
    journal.record_npc_death(npc, catalogs.npcs.name(npc));
    assert_eq!(
        journal.status(quest),
        Some(crate::quest::QuestStatus::Failed)
    );
}
