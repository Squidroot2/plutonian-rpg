//! The desktop console owns keyboard focus while gameplay is paused.
mod commands;
mod hud;
mod plugin;
#[cfg(test)]
mod tests;

pub(crate) use plugin::DeveloperConsole;
