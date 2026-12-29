use super::*;
use crate::{
    content::{CatalogSelection, load_catalogs, test_support::TempDataRoot},
    dialogue::DialogueCatalog,
    quest::QuestCatalog,
    test_app::step_until,
};
use bevy::asset::{AssetPlugin, LoadState, io::AssetSourceBuilder};

const QUEST_STORY: &str = "quests/waystone_road.quest.ron";
const DIALOGUE_STORY: &str = "dialogue/waystone_road.dialogue.ron";

/// Load a catalog through the game's asset loader from `root`.
fn load_in_game<T: ModularCatalog + Clone>(root: &Path) -> Result<T, String> {
    let mut app = App::new();
    app.register_asset_source(
        "data",
        AssetSourceBuilder::platform_default(
            root.to_str().expect("temp data roots are UTF-8"),
            None,
        ),
    )
    .add_plugins((MinimalPlugins, AssetPlugin::default()));
    register_modular::<T>(&mut app);
    let handle: Handle<T> = app
        .world()
        .resource::<AssetServer>()
        .load(format!("data://{}", T::PATH));
    step_until(&mut app, 100_000, |world| {
        matches!(
            world.resource::<AssetServer>().load_state(&handle),
            LoadState::Loaded | LoadState::Failed(_)
        )
    });
    match app.world().resource::<AssetServer>().load_state(&handle) {
        LoadState::Failed(error) => Err(error.to_string()),
        _ => Ok(app
            .world()
            .resource::<Assets<T>>()
            .get(&handle)
            .expect("a loaded catalog is stored")
            .clone()),
    }
}

fn write(root: &Path, path: &str, contents: &str) {
    std::fs::write(root.join(path), contents).expect("fixture file writes");
}

#[test]
fn the_manifest_alone_orders_assembled_content() {
    let shipped_order = TempDataRoot::copy_shipped("composition-order");
    let rewritten = TempDataRoot::copy_shipped("composition-order-rewritten");
    // Recreate the modules in the opposite order and leave a stray file beside
    // them: neither may reach the assembled catalog.
    for folder in ["quests", "dialogue"] {
        let folder = rewritten.path().join(folder);
        let mut files: Vec<_> = std::fs::read_dir(&folder)
            .expect("catalog folder lists")
            .map(|entry| {
                let path = entry.expect("catalog entry reads").path();
                let contents = std::fs::read(&path).expect("catalog file reads");
                std::fs::remove_file(&path).expect("catalog file removes");
                (path, contents)
            })
            .collect();
        files.sort_by(|left, right| right.0.cmp(&left.0));
        std::fs::write(folder.join("a_stray.quest.ron"), "(").expect("stray file writes");
        for (path, contents) in files {
            std::fs::write(path, contents).expect("catalog file rewrites");
        }
    }

    let quests: QuestCatalog = compose_from_root(shipped_order.path()).expect("quests compose");
    let dialogue: DialogueCatalog =
        compose_from_root(shipped_order.path()).expect("dialogue composes");
    for root in [shipped_order.path(), rewritten.path()] {
        let offline: QuestCatalog = compose_from_root(root).expect("quests compose");
        let game: QuestCatalog = load_in_game(root).expect("the game loads quests");
        assert_eq!(offline.authored_order(), quests.authored_order());
        assert_eq!(game.authored_order(), quests.authored_order());
        let offline: DialogueCatalog = compose_from_root(root).expect("dialogue composes");
        let game: DialogueCatalog = load_in_game(root).expect("the game loads dialogue");
        assert_eq!(offline.authored_order(), dialogue.authored_order());
        assert_eq!(game.authored_order(), dialogue.authored_order());
    }

    write(
        rewritten.path(),
        QuestCatalog::PATH,
        r#"Modules([
            "waystone_road.quest.ron",
            "campaign.quest.ron",
            "caravan.quest.ron",
            "frontier.quest.ron",
            "clara_abbey.quest.ron",
        ])"#,
    );
    let reordered: QuestCatalog = compose_from_root(rewritten.path()).expect("quests compose");
    let (mut expected, mut actual) = (quests.authored_order(), reordered.authored_order());
    assert_ne!(expected, actual, "the manifest decides the order");
    let first = crate::quest::QuestId::parse(&actual[0]).expect("an authored ID");
    assert_eq!(reordered.source_of(first), Some(QUEST_STORY));
    expected.sort();
    actual.sort();
    assert_eq!(expected, actual);
}

/// One broken quest or dialogue root and what its diagnostic must name.
struct Fault {
    name: &'static str,
    catalog: &'static str,
    /// Files to overwrite, or remove when there are no contents.
    edits: &'static [(&'static str, Option<&'static str>)],
    expected: &'static [&'static str],
}

fn copy_of(path: &str) -> String {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    std::fs::read_to_string(data.join(path)).expect("shipped module reads")
}

#[test]
fn broken_modules_fail_the_whole_catalog_and_name_their_files() {
    let faults = [
        Fault {
            name: "duplicate-quest",
            catalog: QuestCatalog::PATH,
            edits: &[(
                QuestCatalog::PATH,
                Some(
                    r#"Modules(["campaign.quest.ron", "waystone_road.quest.ron", "copy.quest.ron"])"#,
                ),
            )],
            expected: &["waystone_repair", QUEST_STORY, "quests/copy.quest.ron"],
        },
        Fault {
            name: "duplicate-speaker",
            catalog: DialogueCatalog::PATH,
            edits: &[(
                DialogueCatalog::PATH,
                Some(
                    r#"Modules(["campaign.dialogue.ron", "waystone_road.dialogue.ron", "copy.dialogue.ron"])"#,
                ),
            )],
            expected: &[DIALOGUE_STORY, "dialogue/copy.dialogue.ron"],
        },
        Fault {
            name: "missing-module",
            catalog: QuestCatalog::PATH,
            edits: &[(QUEST_STORY, None)],
            expected: &[QUEST_STORY, "listed in quests/catalog.quest.ron"],
        },
        Fault {
            name: "malformed-module",
            catalog: DialogueCatalog::PATH,
            edits: &[(DIALOGUE_STORY, Some("(profiles: ["))],
            expected: &["dialogue/waystone_road.dialogue.ron: 1:"],
        },
        Fault {
            name: "nested-manifest",
            catalog: QuestCatalog::PATH,
            edits: &[(QUEST_STORY, Some(r#"Modules(["campaign.quest.ron"])"#))],
            expected: &["quests/waystone_road.quest.ron: 1:"],
        },
        Fault {
            name: "invalid-definition",
            catalog: QuestCatalog::PATH,
            edits: &[(
                QUEST_STORY,
                Some(
                    r#"[(id: "waystone_repair", title: "Road", summary: "s", completion: "c",
                    completion_xp: 1, starts_when: [SessionStart], first_objective: "gone",
                    objectives: [(id: "light", title: "t", directions: "d",
                        transitions: [(when: Action(RecoveredCore), to: Complete)])])]"#,
                ),
            )],
            expected: &[
                "quests/waystone_road.quest.ron: ",
                "waystone_repair",
                "gone",
            ],
        },
        Fault {
            name: "misspelled-manifest",
            catalog: QuestCatalog::PATH,
            edits: &[(
                QuestCatalog::PATH,
                Some(r#"Module(["campaign.quest.ron"])"#),
            )],
            expected: &["quests/catalog.quest.ron: 1:", "Modules"],
        },
        Fault {
            name: "empty-manifest",
            catalog: QuestCatalog::PATH,
            edits: &[(QuestCatalog::PATH, Some("Modules([])"))],
            expected: &["quests/catalog.quest.ron: ", "no files"],
        },
        Fault {
            name: "escaping-module",
            catalog: QuestCatalog::PATH,
            edits: &[(
                QuestCatalog::PATH,
                Some(r#"Modules(["../items/catalog.item.ron"])"#),
            )],
            expected: &["quests/catalog.quest.ron: ", "../items/catalog.item.ron"],
        },
        Fault {
            name: "repeated-module",
            catalog: QuestCatalog::PATH,
            edits: &[(
                QuestCatalog::PATH,
                Some(r#"Modules(["campaign.quest.ron", "campaign.quest.ron"])"#),
            )],
            expected: &["quests/catalog.quest.ron: ", "listed twice"],
        },
    ];
    for fault in faults {
        let temp = TempDataRoot::copy_shipped(&format!("composition-{}", fault.name));
        write(temp.path(), "quests/copy.quest.ron", &copy_of(QUEST_STORY));
        write(
            temp.path(),
            "dialogue/copy.dialogue.ron",
            &copy_of(DIALOGUE_STORY),
        );
        for &(path, contents) in fault.edits {
            match contents {
                Some(contents) => write(temp.path(), path, contents),
                None => std::fs::remove_file(temp.path().join(path)).expect("module removes"),
            }
        }
        let (offline, game) = if fault.catalog == QuestCatalog::PATH {
            (
                compose_from_root::<QuestCatalog>(temp.path()).err(),
                load_in_game::<QuestCatalog>(temp.path()).err(),
            )
        } else {
            (
                compose_from_root::<DialogueCatalog>(temp.path()).err(),
                load_in_game::<DialogueCatalog>(temp.path()).err(),
            )
        };
        for error in [offline, game] {
            let error = error.unwrap_or_else(|| panic!("{} must fail", fault.name));
            for expected in fault.expected {
                assert!(error.contains(expected), "{}: {error}", fault.name);
            }
        }
    }
}

#[test]
fn references_across_files_are_checked_after_assembly() {
    let temp = TempDataRoot::copy_shipped("composition-references");
    // The shipped waystone dialogue names a quest authored in another file.
    let catalogs = load_catalogs(temp.path(), CatalogSelection::ALL).expect("split data validates");
    let dialogue = catalogs.dialogue.expect("ALL loads dialogue");
    assert_eq!(
        dialogue.source_of(crate::content::NpcId::Ilo),
        Some(DIALOGUE_STORY)
    );

    let notices = |id: &str| format!(r#"(id: {id}, text: "Notice.")"#);
    write(
        temp.path(),
        DIALOGUE_STORY,
        &format!(
            r#"(
                profiles: [(id: "ilo", name: "Ilo", topics: [(
                    id: "lost_road", label: "Ask", reply: Text("No."),
                    when: [CanStartOnFact(quest: "lost_road", fact: "accepted_waystone_repair")],
                )])],
                notices: [{}, {}, {}],
            )"#,
            notices("waystone_housing_empty"),
            notices("waystone_scrap_full"),
            notices("ilo_count_book"),
        ),
    );
    let error = load_catalogs(temp.path(), CatalogSelection::ALL)
        .err()
        .expect("an unknown quest fails validation")
        .to_string();
    assert!(
        error.starts_with("dialogue/waystone_road.dialogue.ron: Topic ilo/lost_road"),
        "{error}"
    );
}
