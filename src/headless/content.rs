use crate::{
    GameState,
    content::{
        Areas, CatalogSelection, Items, NpcId, Npcs, Recipes, Skills, WorldRules, load_catalogs,
    },
    content::{
        ContentId, Statuses, test_backgrounds, test_enemies, test_items, test_npcs,
        test_placements, test_powers, test_recipes, test_skills, test_statuses,
        test_support::{TempDataRoot, validate_data_root},
        validate_catalogs,
    },
    dialogue::DialogueCatalog,
    headless_harness::{game, game_with_data, step_until},
    loading::LoadStatus,
    quest::{FIND_YOUR_FOOTING, FactCatalog, QuestJournal},
};
use bevy::prelude::*;

#[test]
fn status_catalog_loads_at_boot_and_validates_in_boot_and_tool_paths() {
    let mut app = game();
    step_until(&mut app, 20_000, |world| {
        let state = *world.resource::<State<GameState>>().get();
        assert_ne!(
            state,
            GameState::Failed,
            "boot failed: {:?}",
            world.resource::<LoadStatus>().error
        );
        state == GameState::Title
    });
    let loaded = app.world().resource::<Statuses>();
    assert!(loaded.get(ContentId::new("next_cast_discount")).is_some());
    assert!(loaded.get(ContentId::new("timed_movement_slow")).is_some());

    let mut invalid = test_statuses().clone();
    invalid.statuses[0].group = ContentId::new("missing_group");
    let boot_error = validate_catalogs(crate::content::ValidationCatalogs {
        areas: &crate::content::test_areas(),
        items: test_items(),
        shops: plutonian_game::content::test_shops(),
        enemies: test_enemies(),
        placements: test_placements(),
        npcs: &test_npcs(),
        powers: test_powers(),
        recipes: test_recipes(),
        locations: crate::content::test_locations(),
        backgrounds: &test_backgrounds(),
        skills: test_skills(),
        statuses: &invalid,
    })
    .expect_err("boot validation rejects a status referencing a missing group")
    .to_string();
    assert!(boot_error.contains("missing_group"), "{boot_error}");

    let temp = TempDataRoot::copy_shipped("status-catalog");
    std::fs::write(
        temp.path().join("statuses/catalog.status.ron"),
        r#"(
            groups: [(
                id: "power_cost_discount",
                quantity: PowerCost,
                direction: Decrease,
                unit: Percent,
                combination: Strongest,
                reapplication: Refresh,
                max_instances: 1,
                max_magnitude: 50.0,
            )],
            statuses: [(
                id: "bad_lifetime",
                name: "Bad Lifetime",
                description: "Neither timed nor limited-use.",
                group: "power_cost_discount",
                trigger: ConfirmedHit,
                recipient: SourceActor,
                eligible_actors: [Player],
                required_capabilities: [Casting],
                strength: (direction: Decrease, amount: 25.0, unit: Percent),
            )],
        )"#,
    )
    .expect("invalid status catalog writes");
    let tool_error =
        validate_data_root(temp.path()).expect_err("validator rejects an impossible lifetime");
    assert!(
        tool_error.starts_with("statuses/catalog.status.ron: "),
        "{tool_error}"
    );
    assert!(tool_error.contains("bad_lifetime"), "{tool_error}");
}

/// The group of catalogs that is expected to reject a broken reference.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Boot,
    Session,
}

/// Boot the game, entering a session once the boot group succeeds,
/// and return the failure it reports.
fn loading_failure(app: &mut App, group: Group) -> String {
    let settled = |app: &mut App, goal: GameState| {
        step_until(app, 20_000, |world| {
            let state = *world.resource::<State<GameState>>().get();
            state == goal || state == GameState::Failed
        });
    };
    settled(app, GameState::Title);
    if group == Group::Session {
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title,
            "boot failed: {:?}",
            app.world().resource::<LoadStatus>().error
        );
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        settled(app, GameState::Playing);
    }
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Failed
    );
    app.world()
        .resource::<LoadStatus>()
        .error
        .clone()
        .expect("a failed load says why")
}

#[test]
fn broken_references_are_reported_alike_by_tools_and_loading() {
    // (file, shipped text, broken text, path, owner, field, bad key)
    let cases = [
        (
            Group::Boot,
            "locations/catalog.location.ron",
            r#"area: "old_relay""#,
            r#"area: "missing_area""#,
            [
                "locations/catalog.location.ron",
                "old_relay",
                "field area",
                "missing_area",
            ],
        ),
        (
            Group::Boot,
            "recipes/catalog.recipe.ron",
            r#"id: ""#,
            r#"requires_skill: Some((id: "missing_perk", minimum_rank: 1)), id: ""#,
            [
                "recipes/catalog.recipe.ron",
                "Recipe",
                "field requires_skill",
                "missing_perk",
            ],
        ),
        (
            Group::Boot,
            "powers/catalog.power.ron",
            r#"on_hit_status: Some("frost_pulse_slow")"#,
            r#"on_hit_status: Some("missing_status")"#,
            [
                "powers/catalog.power.ron",
                "frost_pulse",
                "field targeting",
                "missing_status",
            ],
        ),
        (
            Group::Session,
            "quests/caravan.quest.ron",
            r#"depends_on: ["tovan"]"#,
            r#"depends_on: ["missing_npc"]"#,
            [
                "quests/caravan.quest.ron",
                "Quest",
                "field depends_on",
                "missing_npc",
            ],
        ),
        (
            Group::Session,
            "dialogue/campaign.dialogue.ron",
            r#"id: "sella","#,
            r#"id: "missing_speaker","#,
            [
                "dialogue/campaign.dialogue.ron",
                "Speaker Sella",
                "field id",
                "missing_speaker",
            ],
        ),
        (
            Group::Session,
            "world/catalog.world.ron",
            r#"route: "ilo_waystone_rounds""#,
            r#"route: "missing_route""#,
            [
                "world/catalog.world.ron",
                "ilo_rounds_after_waystone_repair",
                "field applies.route",
                "missing_route",
            ],
        ),
    ];
    for (index, (group, file, shipped, broken, needles)) in cases.into_iter().enumerate() {
        let temp = TempDataRoot::copy_shipped(&format!("broken-reference-{index}"));
        let path = temp.path().join(file);
        let text = std::fs::read_to_string(&path).expect("temp catalog reads");
        assert!(text.contains(shipped), "{file} lacks {shipped}");
        std::fs::write(&path, text.replacen(shipped, broken, 1)).expect("temp catalog writes");

        let tool_error = load_catalogs(temp.path(), CatalogSelection::ALL)
            .err()
            .expect("the tool path rejects the reference")
            .to_string();
        for needle in needles {
            assert!(tool_error.contains(needle), "{needle}: {tool_error}");
        }

        let mut app = game_with_data(temp.path());
        let loading_error = loading_failure(&mut app, group);
        let world = app.world();
        match group {
            Group::Boot => {
                assert_eq!(loading_error, tool_error);
                assert!(!world.contains_resource::<Areas>());
                assert!(!world.contains_resource::<Items>());
                assert!(!world.contains_resource::<Npcs>());
                assert!(!world.contains_resource::<Recipes>());
                assert!(!world.contains_resource::<Skills>());
                assert!(!world.contains_resource::<Statuses>());
            }
            Group::Session => {
                assert_eq!(
                    loading_error,
                    format!("Invalid session catalog: {tool_error}")
                );
                // The boot group stays published.
                assert!(world.contains_resource::<Npcs>());
                // The interaction plugin starts with an empty dialogue catalog.
                assert!(
                    world
                        .resource::<DialogueCatalog>()
                        .profile(NpcId::Nemi)
                        .is_none()
                );
                assert!(!world.contains_resource::<WorldRules>());
                assert!(!world.contains_resource::<FactCatalog>());
                assert_eq!(
                    world.resource::<QuestJournal>().status(FIND_YOUR_FOOTING),
                    None
                );
            }
        }
    }
}
