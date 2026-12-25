//! The desktop console owns keyboard focus while gameplay is paused.
mod commands;
mod hud;
mod plugin;
mod skills;

#[cfg(feature = "smoke")]
pub(crate) use plugin::ConsoleToggle;
pub(crate) use plugin::DeveloperConsole;
#[cfg(test)]
pub(crate) mod test_api {
    pub(crate) use super::{
        hud::{Readout, Watches},
        plugin::{configuration, register_systems},
        skills::SkillOverrides,
    };
}
