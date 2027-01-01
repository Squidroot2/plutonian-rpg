//! The Settings menu shared by the title and pause screens.
//!
//! `settings` is the composition point: `SettingsPlugin`, shared types and page spawning.
//! `pages` describes each page's rows and selectable targets.
//! `input` routes validated keyboard and pointer actions through one activation path.
//! `session` tracks which page is open, and `bindings` owns keybind capture and reset.
//! `preferences` owns the discrete edits and saves them.
//! `apply` mirrors preferences onto live targets without file access.
//! `view` presents state on widgets and mutates nothing else.
//! `window_size` decides which windowed sizes the current monitor can hold.
//! `slider` owns continuous-value rows and their keyboard and pointer input.
//!
//! To add a discrete setting:
//!
//! 1. Add its saved field and saver to the gameplay `config` module.
//! 2. Define its resource, insert it from the startup config in `SettingsPlugin::build`,
//!    and add its `Action` variant.
//! 3. Add a `PreferenceAction` and its edit to `preferences`,
//!    and route the `Action` to it in `input`.
//! 4. Add its row to the page in `pages`.
//! 5. Add its label in `view::refresh_labels`,
//!    including the resource in the refresh gate.
//! 6. If something live must follow it, add a system to `apply`,
//!    unless an existing owner (camera, lighting, audio) already reacts to the resource.
mod apply;
mod bindings;
mod input;
mod pages;
mod preferences;
mod session;
mod settings;
mod slider;
mod view;
mod window_size;
pub use settings::*;
