//! One resolution path behind runtime selection, fixture creation, bed writes
//! and inspection.
use super::common::*;
use crate::content::{NpcId, SaveCatalogs};

fn catalogs<'a>(areas: &'a crate::content::Areas, npcs: &'a Npcs) -> SaveCatalogs<'a> {
    test_save_catalogs(areas, npcs, crate::content::test_skills())
}

/// A saved bed checkpoint in its own directory.
fn bed_checkpoint() -> (TestDirectory, Snapshot) {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let snapshot = save_io::read_save(&dir.path()).expect("read the bed save");
    (dir, snapshot)
}

/// What runtime selection does with a staged file.
enum Load {
    Rejects(&'static str),
    /// Loads, leaving a checkpoint that satisfies the check.
    Adjusts(fn(&Snapshot) -> bool),
}

struct Case {
    label: &'static str,
    edit: fn(&mut Snapshot),
    load: Load,
    /// The error from strict fixture creation, when it refuses the file.
    fixture: Option<&'static str>,
}

fn unknown_placement() -> EncounterId {
    EncounterId::Added(ContentId::new("retired_roach"))
}

fn retire_a_placement(snapshot: &mut Snapshot) {
    let id = unknown_placement();
    snapshot.actors.encounters.insert(
        id,
        SavedEncounter {
            actor: SavedActor {
                position: [0.0; 3],
                rotation: Quat::IDENTITY.to_array(),
                dead: true,
            },
        },
    );
    snapshot.actors.corpse_loot.insert(
        id,
        SavedCorpseLoot {
            stacks: Vec::new(),
            scrip: 1,
        },
    );
}

fn carry_an_unissued_key(snapshot: &mut Snapshot) {
    let item = test_items()
        .ids()
        .find(|&item| test_items()[item].is_unique_transferable())
        .expect("a transferable unique item");
    assert!(snapshot.gear.inventory.add(item, 1, test_items()));
}

#[test]
fn entry_points_resolve_saved_references_under_their_own_rules() {
    const CASES: &[Case] = &[
        Case {
            label: "unknown quest",
            edit: |save| {
                let quest = crate::quest::QuestId::new("retired_quest");
                save.player.journal.insert_objective_key(quest, "any");
            },
            load: Load::Rejects("retired_quest"),
            fixture: Some("retired_quest"),
        },
        Case {
            label: "unknown objective",
            edit: |save| {
                save.player
                    .journal
                    .insert_objective_key(LAST_LIGHT, "retired_step");
            },
            load: Load::Rejects("retired_step"),
            fixture: Some("retired_step"),
        },
        Case {
            label: "unknown fact",
            edit: |save| save.player.journal.insert_fact_key("retired_fact"),
            load: Load::Rejects("retired_fact"),
            fixture: Some("retired_fact"),
        },
        Case {
            label: "unknown NPC",
            edit: |save| {
                let record = save.actors.npcs[&NpcId::Nemi].clone();
                save.actors
                    .npcs
                    .insert(NpcId::new("retired_person"), record);
            },
            load: Load::Rejects("retired_person"),
            fixture: Some("retired_person"),
        },
        Case {
            label: "unknown recipe",
            edit: |save| {
                save.player.recipes.learn(ContentId::new("retired_recipe"));
            },
            load: Load::Rejects("retired_recipe"),
            fixture: Some("retired_recipe"),
        },
        Case {
            label: "unissued unique item",
            edit: carry_an_unissued_key,
            load: Load::Rejects("never issued"),
            fixture: Some("never issued"),
        },
        Case {
            label: "retired placement",
            edit: retire_a_placement,
            load: Load::Adjusts(|save| {
                !save.actors.encounters.contains_key(&unknown_placement())
                    && !save.actors.corpse_loot.contains_key(&unknown_placement())
            }),
            fixture: Some("retired_roach"),
        },
        Case {
            label: "gear repair",
            edit: |save| {
                let slots = &mut save.gear.equipment.slots;
                slots.insert(EquipmentSlot::MainHand, ItemKind::FieldArmor);
            },
            load: Load::Adjusts(|save| {
                save.gear.equipment.get(EquipmentSlot::MainHand).is_none()
                    && save.gear.inventory.count(ItemKind::FieldArmor) > 0
            }),
            fixture: None,
        },
    ];
    let (source, _) = bed_checkpoint();
    let areas = crate::content::test_areas();
    let npcs = crate::content::test_npcs();
    for case in CASES {
        let label = case.label;
        let dir = TestDirectory::new();
        let file = dir.0.join("staged.save");
        let mut staged = save_io::read_save(&source.path()).expect("read the source");
        (case.edit)(&mut staged);
        write_unchecked_save(&file, &staged);

        // Inspection reports what is stored, whatever the catalogs think.
        let json = read_document(&file).expect("inspection is structural");
        let input = dir.0.join("fixture.json");
        let output = dir.0.join("fixture.created");
        fs::write(&input, json.to_string()).expect("write fixture JSON");
        match (create_from_json(&input, &output), case.fixture) {
            (Ok(()), None) => assert_eq!(
                read_document(&output).expect("read the created save"),
                json,
                "{label}: creation keeps the fixture's state"
            ),
            (Err(error), Some(needle)) => {
                assert!(error.to_string().contains(needle), "{label}: {error}");
                assert!(!output.exists(), "{label}");
            }
            (result, _) => panic!("{label}: unexpected fixture result {result:?}"),
        }

        let mut slot = SaveSlot::open(Some(dir.0.clone()));
        let mut run = RunSave::default();
        let loaded = slot.load_into(0, &mut run, catalogs(&areas, &npcs));
        match &case.load {
            Load::Rejects(needle) => {
                let error = slot.error().expect("a rejected load explains itself");
                assert!(!loaded && error.contains(needle), "{label}: {error}");
                assert!(run.checkpoint().is_none() && slot.active_path().is_none());
            }
            Load::Adjusts(check) => {
                assert!(loaded, "{label}: {:?}", slot.error());
                assert!(check(run.checkpoint().expect("loaded")), "{label}");
            }
        }
    }
}

#[test]
fn a_bed_write_that_could_not_be_loaded_changes_nothing() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world
        .resource_mut::<QuestJournal>()
        .record_fact(FactId::new("retired_fact"));
    let day = world.resource::<RespawnClock>().day;
    let health = world.get::<Health>(player).expect("health").current();

    interact_with(&mut world, bed);

    assert_eq!(
        fs::read_dir(&dir.0).expect("test directory").count(),
        0,
        "no save or temporary file is written"
    );
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    assert_eq!(world.resource::<SaveNotice>().text, Some("Could not save."));
    assert_eq!(world.resource::<RespawnClock>().day, day);
    assert_eq!(
        world.get::<Health>(player).expect("health").current(),
        health
    );
}
