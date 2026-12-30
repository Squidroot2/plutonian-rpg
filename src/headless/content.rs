use crate::{
    GameState,
    content::{
        Areas, CatalogSelection, Items, Locations, NpcId, Npcs, Recipes, Skills, Statuses,
        WorldRules, catalog_relative_path, load_catalogs,
        test_support::{TempDataRoot, UNKNOWN_AREA_LOCATIONS},
    },
    dialogue::DialogueCatalog,
    headless_harness::{game_with_data, step_until},
    loading::LoadStatus,
    quest::{FIND_YOUR_FOOTING, FactCatalog, QuestJournal},
};
use bevy::prelude::*;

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
    // Boot: a complete minimal Locations catalog naming an unknown area
    // fails during boot, before any boot catalog is published. The
    // needles pin the semantic failure, so a parse failure or an
    // unrelated earlier error fails this case instead of passing alike.
    {
        let temp = TempDataRoot::copy_shipped("broken-reference-boot");
        let locations_path = catalog_relative_path::<Locations>();
        std::fs::write(temp.path().join(locations_path), UNKNOWN_AREA_LOCATIONS)
            .expect("write minimal locations catalog");

        let tool_error = load_catalogs(temp.path(), CatalogSelection::ALL)
            .err()
            .expect("the tool path rejects the reference")
            .to_string();
        for needle in [
            locations_path,
            "nowhere_port",
            "field area",
            "nonexistent_area",
        ] {
            assert!(tool_error.contains(needle), "{needle}: {tool_error}");
        }

        let mut app = game_with_data(temp.path());
        let loading_error = loading_failure(&mut app, Group::Boot);
        let world = app.world();
        assert_eq!(loading_error, tool_error);
        assert!(!world.contains_resource::<Areas>());
        assert!(!world.contains_resource::<Items>());
        assert!(!world.contains_resource::<Npcs>());
        assert!(!world.contains_resource::<Recipes>());
        assert!(!world.contains_resource::<Skills>());
        assert!(!world.contains_resource::<Statuses>());
        assert!(!world.contains_resource::<FactCatalog>());
    }

    // Session: a complete World rules list naming an unknown patrol
    // route fails when the session catalogs load, after boot succeeds.
    // The second rule is the valid auditor-door rule from the world-rule
    // owner test, so the unknown route is the only broken reference.
    {
        let temp = TempDataRoot::copy_shipped("broken-reference-session");
        let world_path = "world/catalog.world.ron";
        std::fs::write(
            temp.path().join(world_path),
            r#"[
                (id: "ilo_rounds", when: Occurred(LitRoadWaystones),
                    applies: NpcRoute(npc: "ilo", route: "no_such_rounds")),
                (id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen),
            ]"#,
        )
        .expect("write world rules catalog");

        let tool_error = load_catalogs(temp.path(), CatalogSelection::ALL)
            .err()
            .expect("the tool path rejects the reference")
            .to_string();
        for needle in [world_path, "ilo_rounds", "applies.route", "no_such_rounds"] {
            assert!(tool_error.contains(needle), "{needle}: {tool_error}");
        }

        let mut app = game_with_data(temp.path());
        let loading_error = loading_failure(&mut app, Group::Session);
        let world = app.world();
        assert_eq!(
            loading_error,
            format!("Invalid session catalog: {tool_error}")
        );
        // The boot group stays published.
        assert!(world.contains_resource::<Npcs>());
        assert!(world.contains_resource::<Statuses>());
        assert!(world.contains_resource::<FactCatalog>());
        // The interaction plugin starts with an empty dialogue catalog.
        assert!(
            world
                .resource::<DialogueCatalog>()
                .profile(NpcId::Nemi)
                .is_none()
        );
        assert!(!world.contains_resource::<WorldRules>());
        assert_eq!(
            world.resource::<QuestJournal>().status(FIND_YOUR_FOOTING),
            None
        );
    }
}
