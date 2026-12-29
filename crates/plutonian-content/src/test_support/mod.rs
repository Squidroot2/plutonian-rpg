//! Shipped catalogs, synthetic builders and temporary data roots for tests.

mod catalogs;
mod data_root;
mod skills;

pub use catalogs::{test_powers, test_statuses};
pub use data_root::{TempDataRoot, append_entry, copy_tree};
pub use skills::{
    SkillBuilder, SkillsBuilder, test_conditional_modifier, test_modifier, test_requirement,
    test_skill_mut, test_skills,
};
