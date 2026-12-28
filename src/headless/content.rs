use crate::{
    GameState,
    content::{
        ContentId, Statuses, test_backgrounds, test_enemies, test_items, test_npcs,
        test_placements, test_powers, test_recipes, test_skills, test_statuses,
        test_support::{TempDataRoot, validate_data_root},
        validate_catalogs,
    },
    headless_harness::{game, step_until},
    loading::LoadStatus,
};
use bevy::prelude::State;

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
