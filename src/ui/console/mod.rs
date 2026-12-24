//! The desktop console owns keyboard focus while gameplay is paused.
mod commands;
mod hud;
mod plugin;
mod skills;
#[cfg(test)]
mod tests;

#[cfg(feature = "smoke")]
pub(crate) use plugin::ConsoleToggle;
pub(crate) use plugin::DeveloperConsole;
