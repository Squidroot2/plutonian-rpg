//! Shipped catalogs, synthetic builders and temporary data roots for tests.

mod catalogs;
mod data_root;
mod quests;
mod skills;

pub use catalogs::{
    RELAY_PIKE, test_backgrounds, test_consequential_placements, test_enemies, test_items,
    test_npcs, test_placements, test_powers, test_recipes, test_relocated_guard_post, test_shops,
    test_statuses,
};
pub use data_root::{
    TempDataRoot, UNKNOWN_AREA_LOCATIONS, append_entry, copy_tree, read_shipped, read_shipped_text,
    shipped_data_root,
};
pub use quests::{defeat_fixture_quest, graph_objective, graph_quest, graph_transition};
pub use skills::{
    SkillBuilder, SkillsBuilder, test_conditional_modifier, test_modifier, test_requirement,
    test_skill_mut, test_skills,
};
