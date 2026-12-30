//! The Settings menu shared by the title and pause screens.
//!
//! `settings` owns the pages, their navigation and the preferences they apply.
//! `slider` owns the continuous-value rows and their keyboard and pointer input.
mod pages;
mod settings;
mod slider;
pub use settings::*;
