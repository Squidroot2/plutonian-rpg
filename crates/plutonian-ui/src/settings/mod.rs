//! The Settings menu shared by the title and pause screens.
//!
//! `settings` owns page construction and panel presentation.
//! `input` routes validated keyboard and pointer actions through one activation path.
//! `preferences` owns the discrete edits and the resources they change.
//! `slider` owns continuous-value rows and their keyboard and pointer input.
mod bindings;
mod input;
mod pages;
mod preferences;
mod session;
mod settings;
mod slider;
pub use settings::*;
