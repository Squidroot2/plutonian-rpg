//! Desktop automation shared by the smoke scenarios and the screenshot drivers.
//!
//! Both drivers run the real desktop renderer, so they share scripted
//! pointer input, compact-layout capture and small profiling helpers
//! instead of reaching into each other's scenario trees.
//! `ScriptText` and `ScriptedTextInput` stay on the `input` submodule:
//! only smoke scenarios type scripted text, so they are not re-exported here.

pub(crate) mod input;

mod compact_capture;
mod helpers;

pub(crate) use compact_capture::{CompactCapture, CompactSize};
pub(crate) use helpers::{directional_shadows_env_override, percentile};
pub(crate) use input::{
    ClickPhase, DesktopInputPlugin, click, send_click_at, send_ui_click, ui_pointer_location,
};
