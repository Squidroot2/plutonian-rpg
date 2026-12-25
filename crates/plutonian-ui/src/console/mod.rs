//! The desktop console owns keyboard focus while gameplay is paused.
mod commands;
mod hud;
mod plugin;
mod skills;

pub use plugin::ConsoleToggle;
pub use plugin::DeveloperConsole;
#[cfg(any(test, feature = "test-support"))]
pub mod test_api {
    pub use super::{
        hud::{Readout, Watches},
        plugin::{configuration, register_systems},
        skills::SkillOverrides,
    };
}
